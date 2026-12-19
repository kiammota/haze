# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
#requires -Version 7.0

[CmdletBinding()]
param(
    [ValidateSet('syntax', 'process')][string[]]$Suite = @('syntax', 'process'),
    [string]$ReportPath
)

$ErrorActionPreference = 'Stop'
$results = @()
$failed = $false
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
foreach ($name in $Suite) {
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    $message = $null
    try {
        switch ($name) {
            'syntax' {
                foreach ($file in Get-ChildItem -LiteralPath $root -Recurse -Filter '*.ps1') {
                    $tokens = $null
                    $errors = $null
                    [void][System.Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$tokens, [ref]$errors)
                    if ($errors.Count) { throw "$($file.FullName): $($errors -join '; ')" }
                }
            }
            'process' { & (Join-Path $PSScriptRoot 'process.Tests.ps1') }
        }
        $status = 'passed'
    } catch {
        $status = 'failed'
        $message = $_.Exception.Message
        $failed = $true
    } finally {
        $timer.Stop()
    }
    $results += [pscustomobject]@{ Suite = $name; Status = $status; Milliseconds = $timer.ElapsedMilliseconds; Error = $message }
    Write-Output "$name : $status"
    if ($message) { Write-Error -Message $message -ErrorAction Continue }
}
if ($ReportPath) {
    $fullPath = [System.IO.Path]::GetFullPath($ReportPath)
    [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($fullPath))
    $results | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $fullPath -Encoding utf8
}
if ($failed) { exit 1 }

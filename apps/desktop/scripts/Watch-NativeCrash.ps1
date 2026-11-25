<#
.SYNOPSIS
Capture unhandled desktop exceptions across repeated development launches.
.DESCRIPTION
Uses an existing Microsoft ProcDump executable. Does not change WER, PageHeap,
registry settings, or the application. Full dumps may contain credentials and
conversation data; keep them local and out of Git.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ProcDumpPath,
    [string]$DumpDirectory = (Join-Path $PSScriptRoot '../target/native-crash/dumps')
)

$ErrorActionPreference = 'Stop'
$taskProcDump = (Resolve-Path -LiteralPath $ProcDumpPath).Path
New-Item -ItemType Directory -Path $DumpDirectory -Force | Out-Null
$taskDumpDirectory = (Resolve-Path -LiteralPath $DumpDirectory).Path

while ($true) {
    $taskDesktop = Get-Process -Name 'deepagent-desktop' -ErrorAction SilentlyContinue |
        Sort-Object StartTime | Select-Object -First 1
    if ($null -eq $taskDesktop) {
        Start-Sleep -Seconds 2
        continue
    }

    Write-Output "Attaching native crash capture to PID $($taskDesktop.Id)"
    & $taskProcDump -accepteula -ma -e -n 1 $taskDesktop.Id $taskDumpDirectory
    # ProcDump exits after its dump count is reached. Wait for that process to
    # finish before rearming, so subsequent app launches are captured too.
    Wait-Process -Id $taskDesktop.Id -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
}

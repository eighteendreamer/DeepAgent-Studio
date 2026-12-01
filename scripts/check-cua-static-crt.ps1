#Requires -Version 7.0
<# Verify a Windows x64 Cua artifact against the upstream static CRT requirement. #>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Dumpbin
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
$dumpbinPath = (Resolve-Path -LiteralPath $Dumpbin).Path
$headers = @(& $dumpbinPath /HEADERS $binaryPath 2>&1)
if ($LASTEXITCODE -ne 0) { throw "Cannot read PE headers: $binaryPath" }
if (-not ($headers -match '^\s*8664 machine')) { throw "Expected a Windows x64 PE: $binaryPath" }
$imports = @(& $dumpbinPath /DEPENDENTS $binaryPath 2>&1)
if ($LASTEXITCODE -ne 0) { throw "Cannot read PE dependencies: $binaryPath" }
$dynamicCrt = $imports | Select-String -Pattern '(?i)\b(?:VCRUNTIME|MSVCP|CONCRT|UCRTBASE|api-ms-win-crt-)[^\s]*\.dll\b'
if ($dynamicCrt) { throw "Dynamic VC/UCRT dependency in ${binaryPath}: $($dynamicCrt -join ', ')" }
[pscustomobject]@{
    binary = $binaryPath
    architecture = 'x86_64'
    sha256 = (Get-FileHash -LiteralPath $binaryPath -Algorithm SHA256).Hash.ToLowerInvariant()
    dependencies = @($imports | ForEach-Object {
        if ($_ -match '^\s*([^\s]+\.dll)\s*$') { $Matches[1] }
    })
}

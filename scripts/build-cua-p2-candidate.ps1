#Requires -Version 7.0
<#
.SYNOPSIS
Builds an isolated P2 experiment from fixed Cua sources; never installs it.
.EXAMPLE
pwsh -File scripts/build-cua-p2-candidate.ps1 -SourceRepository D:/sources/cua
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRepository,
    [string]$Toolchain = 'stable',
    [switch]$Baseline
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repoRoot = Split-Path $PSScriptRoot -Parent
$revision = '4faf963cb8744a104d920ad1a822a13d02a219d3'
$expectedLock = '293b1d2223226ea015c11d0a05d72ce5ebc4412e57c0d7f1ec32df5abf127da4'
$source = (Resolve-Path -LiteralPath $SourceRepository).Path
$patches = @(
    'docs/patches/cua-driver-0.69.0-legacy-dpi-wgc.patch',
    'docs/patches/cua-driver-0.69.0-exact-text-target.patch'
) | ForEach-Object { Join-Path $repoRoot $_ }
$stage = Join-Path $repoRoot ('target/cua-p2-build-' + [guid]::NewGuid().ToString('N'))
$previousRevision = [Environment]::GetEnvironmentVariable('CUA_DRIVER_GIT_SHA')

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed (exit $LASTEXITCODE)" }
}

New-Item -ItemType Directory -Path $stage | Out-Null
try {
    $archive = Join-Path $stage 'source.tar'
    Invoke-Checked git @('-C', $source, 'archive', '--format=tar', "--output=$archive", $revision,
        'libs/cua-driver', 'libs/cua/crates', 'libs/cua/Cargo.toml',
        'libs/cua/skills', 'libs/images/sandbox-images.json')
    Invoke-Checked tar @('-xf', $archive, '-C', $stage)
    $driverRoot = Join-Path $stage 'libs/cua-driver/rust'
    $lock = Join-Path $driverRoot 'Cargo.lock'
    if ((Get-FileHash -LiteralPath $lock -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expectedLock) {
        throw 'Fixed source lockfile hash mismatch'
    }
    if (-not $Baseline) {
        # git apply resolves paths from the owning repository root. The explicit
        # prefix confines this patch to the newly exported directory.
        $relativeStage = [IO.Path]::GetRelativePath($repoRoot, $stage).Replace('\', '/')
        foreach ($patch in $patches) {
            Invoke-Checked git @('-C', $repoRoot, 'apply', '--check', "--directory=$relativeStage", $patch)
            Invoke-Checked git @('-C', $repoRoot, 'apply', "--directory=$relativeStage", $patch)
        }
    }
    $suffix = if ($Baseline) { '' } else { '+deepagent-wgc-text-probe' }
    $env:CUA_DRIVER_GIT_SHA = $revision + $suffix
    $compiler = & rustc "+$Toolchain" --version
    if ($LASTEXITCODE -ne 0) { throw 'Selected Rust toolchain unavailable' }
    # Run at the host root, matching the recorded development experiment.
    # This debug executable is NOT a statically linked release/distribution.
    Push-Location $repoRoot
    try {
        Invoke-Checked cargo @("+$Toolchain", 'build', '--manifest-path',
            (Join-Path $driverRoot 'Cargo.toml'), '--locked', '-p', 'cua-driver',
            '-j', '1', '--config', 'profile.dev.debug=0')
    } finally { Pop-Location }
    $targetOverride = [Environment]::GetEnvironmentVariable('CARGO_TARGET_DIR')
    $targetRoot = if ([string]::IsNullOrWhiteSpace($targetOverride)) {
        Join-Path $driverRoot 'target'
    } else {
        [IO.Path]::GetFullPath($targetOverride, $repoRoot)
    }
    $binary = Join-Path $targetRoot 'debug/cua-driver.exe'
    $metadata = [ordered]@{
        purpose = 'P2 development experiment only; not installed or production trusted'
        sourceRevision = $revision
        baseline = [bool]$Baseline
        rustc = ($compiler -join "`n")
        lockSHA256 = $expectedLock
        patches = if ($Baseline) { @() } else { @($patches | ForEach-Object {
            [ordered]@{ path = [IO.Path]::GetRelativePath($repoRoot, $_).Replace('\', '/'); sha256 = (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant() }
        }) }
        binary = $binary
        binarySHA256 = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $metadata | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $stage 'build.json') -Encoding utf8NoBOM
    $metadata | ConvertTo-Json
} finally {
    [Environment]::SetEnvironmentVariable('CUA_DRIVER_GIT_SHA', $previousRevision)
}

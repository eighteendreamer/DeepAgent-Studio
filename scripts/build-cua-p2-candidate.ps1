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
    [switch]$Baseline,
    [switch]$ReleaseCandidate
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
$previousEncodedFlags = [Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS')
$previousTargetDir = [Environment]::GetEnvironmentVariable('CARGO_TARGET_DIR')

if ($ReleaseCandidate -and ($Baseline -or $Toolchain -ne '1.97.1')) {
    throw 'Release candidate requires patched sources and explicit -Toolchain 1.97.1'
}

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
    if ($ReleaseCandidate -and $compiler -notmatch '^rustc 1\.97\.1 ') {
        throw 'Release compiler does not match the fixed upstream toolchain'
    }
    $targetOverride = [Environment]::GetEnvironmentVariable('CARGO_TARGET_DIR')
    $targetRoot = if ([string]::IsNullOrWhiteSpace($targetOverride)) {
        Join-Path $driverRoot 'target'
    } else {
        [IO.Path]::GetFullPath($targetOverride, $repoRoot)
    }
    $env:CARGO_TARGET_DIR = $targetRoot
    if ($ReleaseCandidate) {
        # Cargo gives encoded flags precedence, even when the value is empty.
        # Explicitly set its documented unit-separated argument list; converting
        # $null through SetEnvironmentVariable can leave an empty override.
        $env:CARGO_ENCODED_RUSTFLAGS = '-C' + [char]0x1f + 'target-feature=+crt-static'
    }
    # Development preserves the recorded host-root experiment. Release uses
    # the upstream workspace configuration and explicit static target flags.
    Push-Location $(if ($ReleaseCandidate) { $driverRoot } else { $repoRoot })
    try {
        $buildArguments = @("+$Toolchain", 'build', '--manifest-path',
            (Join-Path $driverRoot 'Cargo.toml'), '--locked', '-p', 'cua-driver',
            '-j', '1')
        if ($ReleaseCandidate) {
            $buildArguments += @('-p', 'cursor-theme-cli', '-p', 'cua-driver-uia', '-p', 'cua-driver-sdk',
                '--release', '--target', 'x86_64-pc-windows-msvc')
        } else { $buildArguments += @('--config', 'profile.dev.debug=0') }
        Invoke-Checked cargo $buildArguments
    } finally { Pop-Location }
    $outputDir = if ($ReleaseCandidate) { Join-Path $targetRoot 'x86_64-pc-windows-msvc/release' } else { Join-Path $targetRoot 'debug' }
    $binary = Join-Path $outputDir 'cua-driver.exe'
    $crtChecks = @()
    if ($ReleaseCandidate) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
        $vsLocation = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($LASTEXITCODE -ne 0 -or -not $vsLocation) { throw 'MSVC installation unavailable for dependency inspection' }
        $dumpbin = Get-ChildItem -Path (Join-Path $vsLocation 'VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe') |
            Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
        foreach ($name in @('cua-driver.exe', 'cua-cursor-theme.exe', 'cua-driver-uia.exe', 'cua_driver_sdk.dll')) {
            $crtChecks += & (Join-Path $PSScriptRoot 'check-cua-static-crt.ps1') -Binary (Join-Path $outputDir $name) -Dumpbin $dumpbin
        }
    }
    $metadata = [ordered]@{
        purpose = if ($ReleaseCandidate) { 'P2 unsigned release candidate; not installed or production trusted' } else { 'P2 development experiment only; not installed or production trusted' }
        buildProfile = if ($ReleaseCandidate) { 'release' } else { 'dev' }
        sourceRevision = $revision
        baseline = [bool]$Baseline
        rustc = ($compiler -join "`n")
        targetRustFlags = if ($ReleaseCandidate) { @('-C', 'target-feature=+crt-static') } else { @() }
        lockSHA256 = $expectedLock
        patches = if ($Baseline) { @() } else { @($patches | ForEach-Object {
            [ordered]@{ path = [IO.Path]::GetRelativePath($repoRoot, $_).Replace('\', '/'); sha256 = (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant() }
        }) }
        binary = $binary
        binarySHA256 = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
        staticCrtChecks = $crtChecks
    }
    $metadata | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $stage 'build.json') -Encoding utf8NoBOM
    $metadata | ConvertTo-Json -Depth 6
} finally {
    $restore = @{
        CUA_DRIVER_GIT_SHA = $previousRevision
        CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
        CARGO_TARGET_DIR = $previousTargetDir
    }
    foreach ($entry in $restore.GetEnumerator()) {
        if ($null -eq $entry.Value) {
            Remove-Item -LiteralPath "Env:$($entry.Key)" -ErrorAction SilentlyContinue
        } else {
            Set-Item -LiteralPath "Env:$($entry.Key)" -Value $entry.Value
        }
    }
}

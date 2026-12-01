#Requires -Version 7.0
<# Create a reviewable MCP-only archive; never installs or publishes it. #>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BuildMetadata,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$Dumpbin
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repoRoot = Split-Path $PSScriptRoot -Parent
$metadataPath = (Resolve-Path -LiteralPath $BuildMetadata).Path
$build = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-Json
$profile = $build.PSObject.Properties['buildProfile']
if ($null -eq $profile -or $profile.Value -ne 'release' -or $build.baseline -or $build.rustc -notmatch '^rustc 1\.97\.1 ') {
    throw 'Packaging requires a patched release build with the upstream compiler'
}
$sourceRoot = Join-Path (Split-Path $metadataPath -Parent) 'libs/cua-driver/rust'
$lockPath = Join-Path $sourceRoot 'Cargo.lock'
if ((Get-FileHash -LiteralPath $lockPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $build.lockSHA256) {
    throw 'Build source lockfile changed'
}
foreach ($patch in $build.patches) {
    $patchPath = [IO.Path]::GetFullPath($patch.path, $repoRoot)
    if (-not $patchPath.StartsWith($repoRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or
        (Get-FileHash -LiteralPath $patchPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $patch.sha256) {
        throw 'Build patch identity changed'
    }
}
$output = [IO.Path]::GetFullPath($OutputDirectory, $repoRoot)
$targetRoot = Join-Path $repoRoot 'target'
if (-not $output.StartsWith($targetRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Candidate package output must be inside this workspace target directory'
}
if (Test-Path -LiteralPath $output) { throw 'Candidate package output already exists; refusing to overwrite' }
$binaryRoot = Split-Path ([IO.Path]::GetFullPath($build.binary)) -Parent
$binaries = @('cua-driver.exe', 'cua-cursor-theme.exe', 'cua-driver-uia.exe')
$verified = foreach ($name in $binaries) {
    $file = Join-Path $binaryRoot $name
    $record = @($build.staticCrtChecks | Where-Object { [IO.Path]::GetFileName($_.binary) -eq $name })
    if ($record.Count -ne 1) { throw "Missing unique build verification: $name" }
    $inspection = & (Join-Path $PSScriptRoot 'check-cua-static-crt.ps1') -Binary $file -Dumpbin $Dumpbin
    if ($inspection.sha256 -ne $record[0].sha256) { throw "Build artifact changed: $name" }
    $inspection
}
New-Item -ItemType Directory -Path $output | Out-Null
$payload = Join-Path $output 'payload'
$runtime = Join-Path $payload 'runtime'
$notices = Join-Path $payload 'notices'
$sources = Join-Path $payload 'sources'
foreach ($directory in @($runtime, $notices, $sources)) { New-Item -ItemType Directory -Path $directory | Out-Null }
foreach ($name in $binaries) { Copy-Item -LiteralPath (Join-Path $binaryRoot $name) -Destination $runtime }
Copy-Item -LiteralPath (Join-Path $repoRoot 'apps/desktop/src-tauri/resources/plugins/computer-control/LICENSE-CUA') -Destination (Join-Path $notices 'LICENSE-CUA')
Copy-Item -LiteralPath (Join-Path $sourceRoot 'THIRD_PARTY_NOTICES.md') -Destination $notices
Copy-Item -LiteralPath (Join-Path $repoRoot 'docs/licenses/MPL-2.0.txt') -Destination $notices
Copy-Item -LiteralPath $lockPath -Destination $sources
foreach ($patch in $build.patches) { Copy-Item -LiteralPath (Join-Path $repoRoot $patch.path) -Destination $sources }

# Cargo's documented package/license/repository formatting avoids putting local
# checkout paths into the published inventory. Registry source archives are
# checked against the fixed Cargo.lock before being offered with the package.
$tree = @(& cargo +1.97.1 tree --manifest-path (Join-Path $sourceRoot 'Cargo.toml') --locked --offline `
    --target x86_64-pc-windows-msvc -p cua-driver -p cursor-theme-cli -p cua-driver-uia `
    -e normal --prefix none --format '{p}|{l}|{r}')
if ($LASTEXITCODE -ne 0) { throw 'Cannot obtain the fixed normal dependency inventory' }
$checksums = @{}
foreach ($block in [regex]::Matches([IO.File]::ReadAllText($lockPath), '(?ms)^\[\[package\]\]\r?\n(.*?)(?=^\[\[package\]\]|\z)')) {
    $body = $block.Groups[1].Value
    $name = [regex]::Match($body, '(?m)^name = "([^"]+)"').Groups[1].Value
    $version = [regex]::Match($body, '(?m)^version = "([^"]+)"').Groups[1].Value
    $checksum = [regex]::Match($body, '(?m)^checksum = "([a-f0-9]{64})"').Groups[1].Value
    if ($checksum) { $checksums["$name-$version"] = $checksum }
}
$cargoRoot = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$inventory = [ordered]@{}
foreach ($line in $tree) {
    # Multiple selected root packages are separated by blank lines by cargo tree.
    if ([string]::IsNullOrWhiteSpace($line)) { continue }
    $parts = $line -split '\|', 3
    if ($parts.Count -ne 3 -or $parts[0] -notmatch '^([\w-]+) v([^\s]+)') { throw "Unexpected Cargo tree record: $line" }
    $name = $Matches[1]; $version = $Matches[2]; $key = "$name-$version"
    if ($inventory.Contains($key)) { continue }
    $license = $parts[1] -replace ' \(\*\)$', ''
    if (-not $license.Trim()) { throw "Dependency has no declared license: $key" }
    $licenseFiles = @()
    $sourceOffer = $null
    if ($checksums.ContainsKey($key)) {
        $crateRoots = @(Get-ChildItem -Path (Join-Path $cargoRoot "registry/src/*/$key") -Directory)
        if ($crateRoots.Count -ne 1) { throw "Cannot uniquely locate dependency source: $key" }
        $licenseFiles = @(Get-ChildItem -LiteralPath $crateRoots[0].FullName -File -Force | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT|UNLICENSE)([.-]|$)'
        })
        if ($licenseFiles.Count -gt 0) {
            $destination = Join-Path $notices $key
            New-Item -ItemType Directory -Path $destination | Out-Null
            foreach ($file in $licenseFiles) { Copy-Item -LiteralPath $file.FullName -Destination $destination }
        }
        if ($license -match 'MPL-2\.0' -or $licenseFiles.Count -eq 0) {
            $archives = @(Get-ChildItem -Path (Join-Path $cargoRoot "registry/cache/*/$key.crate") -File)
            if ($archives.Count -ne 1 -or (Get-FileHash -LiteralPath $archives[0].FullName -Algorithm SHA256).Hash.ToLowerInvariant() -ne $checksums[$key]) {
                throw "Cannot verify dependency source offer: $key"
            }
            Copy-Item -LiteralPath $archives[0].FullName -Destination $sources
            $sourceOffer = "sources/$key.crate"
        }
    }
    $inventory[$key] = [ordered]@{ name = $name; version = $version; license = $license; repository = $parts[2] -replace ' \(\*\)$', ''; noticeFiles = @($licenseFiles | ForEach-Object { "notices/$key/$($_.Name)" }); sourceOffer = $sourceOffer }
}
@($inventory.Values) | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $notices 'dependencies.json') -Encoding utf8NoBOM
$provenance = [ordered]@{
    distribution = 'DeepAgent Cua MCP release candidate'; version = '0.69.0+deepagent.p2.1'
    upstreamRevision = $build.sourceRevision; compiler = $build.rustc; buildProfile = $build.buildProfile
    target = 'x86_64-pc-windows-msvc'; signed = $false; lockSHA256 = $build.lockSHA256
    patches = $build.patches; files = @($verified | ForEach-Object { [ordered]@{ path = "runtime/$([IO.Path]::GetFileName($_.binary))"; sha256 = $_.sha256; dependencies = $_.dependencies } })
}
$provenance | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $payload 'provenance.json') -Encoding utf8NoBOM
$archive = Join-Path $output 'deepagent-cua-driver-0.69.0-p2.1-windows-x64.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($payload, $archive, [IO.Compression.CompressionLevel]::Optimal, $false)
$manifest = [ordered]@{ schemaVersion = 1; downloadUrl = $null; archive = [IO.Path]::GetFileName($archive); archiveSHA256 = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant(); sizeBytes = (Get-Item -LiteralPath $archive).Length; provenance = $provenance }
$manifest | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $output 'artifact-manifest.json') -Encoding utf8NoBOM
$manifest | ConvertTo-Json -Depth 8

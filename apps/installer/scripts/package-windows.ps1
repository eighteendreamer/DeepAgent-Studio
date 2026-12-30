# Run with PowerShell 7 on a Windows x64 build host.
[CmdletBinding()]
param([switch]$Development)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
$desktop = Join-Path $root 'apps/desktop'
$config = Get-Content -LiteralPath "$desktop/src-tauri/tauri.conf.json" -Raw -Encoding utf8 | ConvertFrom-Json
$version = $config.version
$ui = Get-Content -LiteralPath "$root/apps/installer/src-tauri/tauri.conf.json" -Raw -Encoding utf8 | ConvertFrom-Json
$package = Get-Content -LiteralPath "$desktop/package.json" -Raw -Encoding utf8 | ConvertFrom-Json
$cargo = (Select-String -LiteralPath "$desktop/src-tauri/Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (!$version -or $ui.version -cne $version -or $package.version -cne $version -or $cargo -cne $version) {
    throw 'Desktop package, Cargo, desktop Tauri and installer Tauri versions must match'
}
if ($Development -and $version -cnotmatch '^\d+\.\d+\.\d+-dev\.\d+$') {
    throw 'Development packaging requires an explicit x.y.z-dev.N version'
}
if (!$Development -and !$env:WINDOWS_CERTIFICATE) {
    throw 'Windows release builds require WINDOWS_CERTIFICATE for the sandbox helper'
}
if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') { throw 'Expected a Windows x64 MSVC host' }

$previousKey = $env:TAURI_SIGNING_PRIVATE_KEY
$override = $null
Push-Location $desktop
try {
    if (!$previousKey) { $env:TAURI_SIGNING_PRIVATE_KEY = (Resolve-Path '.tmp/deepagent-studio-updater.key').Path }
    $options = @('build', '--bundles', 'nsis', '--ci')
    if ($Development) {
        # Use the project's dev helper builder. Do not reuse stale sandbox resources.
        $hook = $config.build.beforeBuildCommand
        $expected = 'node scripts/prepare-sandbox-helper.cjs build'
        if (!$hook.Contains($expected)) { throw 'Sandbox build hook has changed. Review the development configuration.' }
        $devHook = $hook.Replace($expected, 'node scripts/prepare-sandbox-helper.cjs dev')
        # Pass a file so pnpm.cmd does not reinterpret JSON quotes or shell operators.
        $override = Join-Path ([IO.Path]::GetTempPath()) ("deepagent-{0}.json" -f [guid]::NewGuid())
        @{ build = @{ beforeBuildCommand = $devHook } } | ConvertTo-Json | Set-Content -LiteralPath $override -Encoding utf8
        $options += @('--config', $override)
        Write-Warning 'Local development only. The sandbox helper uses development signing policy.'
    }
    $started = [DateTime]::UtcNow
    '' | pnpm tauri @options
    if ($LASTEXITCODE) { throw 'Desktop build failed. Do not reuse existing installers.' }
} finally {
    $env:TAURI_SIGNING_PRIVATE_KEY = $previousKey
    Pop-Location
    if ($override -and (Test-Path -LiteralPath $override)) { Remove-Item -LiteralPath $override }
}

$release = Join-Path $desktop 'src-tauri/target/release'
$nsis = Get-Item -LiteralPath "$release/bundle/nsis/DeepAgent Studio_$($version)_x64-setup.exe"
$sig = Get-Item -LiteralPath "$($nsis.FullName).sig"
$nsi = Get-Item -LiteralPath "$release/nsis/x64/installer.nsi"
foreach ($file in @($nsis, $sig, $nsi)) {
    if (!$file.Length -or $file.LastWriteTimeUtc -lt $started) { throw "Stale or empty build output: $file" }
}
$output = Join-Path $root "target/installer-package/output/$version"
& "$PSScriptRoot/build-bootstrapper.ps1" -Nsis $nsis.FullName -NsisScript $nsi.FullName -OutputDirectory $output
$setup = Get-Item -LiteralPath "$output/DeepAgent-Studio-Setup-x64.exe"
if ($setup.Length -le $nsis.Length -or $setup.LastWriteTimeUtc -lt $started -or $setup.VersionInfo.ProductVersion -cne $version) {
    throw 'Check the branded installer version and embedded payload'
}
Write-Host "Manual installation: $($setup.FullName)"
Write-Host "Updater only: $($nsis.FullName) and $($sig.Name)"

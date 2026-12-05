param([switch]$Fetch)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$outputRoot = Join-Path $repoRoot 'target/git-sdk-probe'
$tempRoot = Join-Path $outputRoot 'tmp'
New-Item -ItemType Directory -Force $tempRoot | Out-Null
$savedEnv = @{}
foreach ($name in @('TEMP', 'TMP', 'CARGO_TARGET_DIR')) {
    $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}

function Invoke-ProbeCargo {
    param([string]$Name, [string[]]$CargoArgs)
    & cargo @CargoArgs 2>&1 | Tee-Object -FilePath (Join-Path $outputRoot "$Name.log")
    if ($LASTEXITCODE -ne 0) { throw "P0 $Name failed with exit code $LASTEXITCODE" }
}

try {
    $env:TEMP = $tempRoot
    $env:TMP = $tempRoot
    $env:CARGO_TARGET_DIR = Join-Path $outputRoot 'build'
    Write-Output "P0 builds and disposable repositories: $outputRoot"
    if ($Fetch) {
        Invoke-ProbeCargo -Name 'fetch' -CargoArgs @('fetch', '--manifest-path', $manifest, '--locked')
    }
    Invoke-ProbeCargo -Name 'fmt' -CargoArgs @('fmt', '--manifest-path', $manifest, '--all', '--', '--check')
    Invoke-ProbeCargo -Name 'clippy' -CargoArgs @('clippy', '--manifest-path', $manifest, '--offline', '--locked', '--all-targets', '-j', '1', '--', '-D', 'warnings')
    Invoke-ProbeCargo -Name 'green' -CargoArgs @('test', '--manifest-path', $manifest, '--offline', '--locked', '-j', '1', '--', '--test-threads=1', '--nocapture')
}
finally {
    foreach ($name in $savedEnv.Keys) {
        [Environment]::SetEnvironmentVariable($name, $savedEnv[$name], 'Process')
    }
}

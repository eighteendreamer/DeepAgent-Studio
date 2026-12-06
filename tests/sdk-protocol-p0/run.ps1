param(
    [ValidateSet('All', 'Green', 'Red')]
    [string]$Mode = 'All',
    [string]$EvidenceDirectory = 'D:/DeepAgent-TestTemp/sdk-p0'
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$env:TEMP = $EvidenceDirectory
$env:TMP = $EvidenceDirectory
$env:CARGO_TERM_COLOR = 'never'
New-Item -ItemType Directory -Force -Path $EvidenceDirectory | Out-Null
$perl = Join-Path $repoRoot 'target/native-tools/strawberry-perl-5.40.5.1/perl/bin/perl.exe'
if (Test-Path -LiteralPath $perl) { $env:OPENSSL_SRC_PERL = $perl }
$arguments = @('test', '--manifest-path', $manifest, '--target-dir', (Join-Path $repoRoot 'target'),
    '--target', 'x86_64-pc-windows-msvc', '--offline', '--locked')

if ($Mode -in @('All', 'Green')) {
    & cargo @arguments -- --test-threads=1 2>&1 |
        Tee-Object -FilePath (Join-Path $EvidenceDirectory 'green.txt')
    if ($LASTEXITCODE -ne 0) { throw 'SDK capability probes failed; see green.txt.' }
}
if ($Mode -eq 'Red') {
    & cargo @arguments --test migration_red 2>&1 | Tee-Object -FilePath (Join-Path $EvidenceDirectory 'migration-green.txt')
    if ($LASTEXITCODE -ne 0) { throw 'Migrated protocol regression failed.' }
}
exit 0

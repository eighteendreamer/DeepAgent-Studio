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
if ($Mode -in @('All', 'Red')) {
    $result = & cargo @arguments --test migration_red -- --ignored --test-threads=1 2>&1
    $resultCode = $LASTEXITCODE
    $result | Tee-Object -FilePath (Join-Path $EvidenceDirectory 'migration-red.txt')
    $text = $result -join "`n"
    $expectedFailures = @('production_must_reject_chat_envelope_rejected_by_sdk',
        'production_must_report_unknown_responses_instead_of_silent_success')
    if ($resultCode -ne 101 -or $text -notmatch 'test result: FAILED\. 0 passed; 2 failed;') {
        throw 'Red baseline changed or failed to execute. Inspect migration-red.txt; do not accept a compile error as a red test.'
    }
    foreach ($name in $expectedFailures) {
        if ($text -notmatch "test $name \.\.\. FAILED") { throw "Missing expected behavioral failure: $name" }
    }
    Write-Output 'P0: both known production gaps reproduced; raw Cargo red tests still exit 101.'
}
exit 0

#requires -Version 7.2
[CmdletBinding()]
param(
  [ValidateSet('Check','Trial','Store')][string] $Mode = 'Check',
  [string] $Version = '1.0.0.0',
  [string] $Repo = (Split-Path -Parent $PSScriptRoot),
  [string] $OutDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repoPath=(Resolve-Path -LiteralPath $Repo).Path
$layout=Join-Path $PSScriptRoot 'layout.cjs'
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
  & $Program @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}
function Get-MakeAppx {
  $path=Get-Command MakeAppx.exe -ErrorAction SilentlyContinue
  if ($path) {return $path.Source}
  $sdk=Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
  $exe=Get-ChildItem -Path "$sdk/*/x64/makeappx.exe" -File |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
  if (!$exe) {throw 'Install Windows 10/11 SDK with MakeAppx. SignTool is only needed when optional Authenticode signing is enabled.'}
  return $exe.FullName
}
[xml]$manifest=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw -Encoding utf8
if ($manifest.Package.Identity.Name -ne 'Eighteen.DeepAgent-Studio' -or
    $manifest.Package.Identity.Publisher -ne 'CN=F1AEF9F7-29C8-43E8-9267-E32F4995FE09' -or
    $manifest.Package.Properties.PublisherDisplayName -ne '程序员Eighteen' -or
    $manifest.Package.Identity.ProcessorArchitecture -ne 'x64') {
  throw 'AppxManifest identity does not match the Microsoft Store listing.'
}
Write-Host "MSIX: $($manifest.Package.Identity.Name) / $($manifest.Package.Identity.Publisher) / $($manifest.Package.Properties.PublisherDisplayName) / $Version"
$nodeMajor=& node -p 'process.versions.node.split(".")[0]'
if ($LASTEXITCODE -or [int]$nodeMajor -lt 24) {throw 'Use Node.js 24 or newer.'}
Invoke-Checked node @($layout,'check',$repoPath,$Version)
Invoke-Checked node @('--test',(Join-Path $PSScriptRoot 'layout.test.cjs'))
if ($Mode -eq 'Check') {
  Write-Host 'Source compatibility check only. Build uses committed HEAD. No package created.'
  Write-Host 'v4 | Project Ed25519 + SHA-256. No PFX or timestamp required for this workflow.'
  return
}
if (!$IsWindows -or [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne 'X64') {throw 'Use x64 Windows.'}
foreach ($tool in @('git','pnpm.cmd','cargo','rustc')) { [void](Get-Command $tool) }
$make=Get-MakeAppx
# Keep local distributables separate from disposable build outputs.
if (!$OutDir) {$OutDir=Join-Path (Split-Path -Parent $repoPath) "DeepAgent-Studio-MSIX/$Mode"}
$OutDir=[IO.Path]::GetFullPath($OutDir)
$prefix=if ($Mode -eq 'Trial') {'DO-NOT-SUBMIT-Trial-'} else {''}
$output=Join-Path $OutDir "${prefix}DeepAgent-Studio_${Version}_x64.msix"
if (Test-Path -LiteralPath $output) {throw "Already exists, move the old package or specify -OutDir: $output"}
$sha=(& git -C $repoPath rev-parse --verify HEAD)
if ($LASTEXITCODE -or !$sha) {throw 'Repo must be a local Git checkout.'}
Write-Host "Building $sha in an isolated checkout. Uncommitted edits are EXCLUDED."
# Keep the disposable checkout close to the drive root. NSIS still evaluates
# every bundled resource path while generating installer.nsi, and deeply nested
# skill references can exceed the Windows legacy path limit under %TEMP%.
$workRoot=Join-Path ([IO.Path]::GetPathRoot($repoPath)) 'd'
[void][IO.Directory]::CreateDirectory($workRoot)
$work=Join-Path $workRoot ('da-'+[guid]::NewGuid().ToString('N').Substring(0,10))
$source=Join-Path $work 'checkout'
$stage=Join-Path $work 'layout'
$names=@('WINDOWS_CERTIFICATE','WINDOWS_CERTIFICATE_PASSWORD','WINDOWS_TIMESTAMP_URL','TAURI_SIGNING_PRIVATE_KEY','TAURI_SIGNING_PRIVATE_KEY_PASSWORD','CARGO_TARGET_DIR','CARGO_BUILD_TARGET','TAURI_ENV_DEBUG','TAURI_ENV_TARGET_TRIPLE','VITE_MSIX_STORE','DEEPAGENT_SANDBOX_PUBLIC_KEY')
$previous=@{}
foreach($n in $names) {$previous[$n]=[Environment]::GetEnvironmentVariable($n)}
$null=New-Item -ItemType Directory -Path $work
try {
  foreach ($n in $names) {Set-Item -LiteralPath "Env:$n" -Value $null}
  New-Item -ItemType File -Path (Join-Path $work '.store-temp') | Out-Null
  Invoke-Checked git @('-c','core.longpaths=true','clone','--local','--no-hardlinks','--no-checkout','--quiet','--',$repoPath,$source)
  # Never materialize the optional offensive-security reference bundle in
  # the Store checkout. Defender quarantined its contents and the old MSIX.
  $excludedSkill='apps/desktop/src-tauri/resources/skills/reverse'
  $patterns=Join-Path $source '.git/info/sparse-checkout'
  [void][IO.Directory]::CreateDirectory((Split-Path -Parent $patterns))
  [IO.File]::WriteAllText($patterns,"/*`n!/$excludedSkill/`n")
  Invoke-Checked git @('-C',$source,'-c','core.longpaths=true','-c','core.sparseCheckout=true','-c','core.sparseCheckoutCone=false','checkout','--quiet','--detach',$sha)
  if ((Test-Path -LiteralPath (Join-Path $source $excludedSkill)) -or
      (& git -C $source rev-parse HEAD) -ne $sha) {throw 'Unexpected Store checkout or skill contents.'}
  Write-Host "Verified isolated HEAD $sha. Optional reverse skill excluded."
  Invoke-Checked node @($layout,'prepare',$source,$Version)
  Push-Location (Join-Path $source 'apps/desktop')
  try {
    Invoke-Checked pnpm.cmd @('install','--frozen-lockfile')
    $env:VITE_MSIX_STORE='1'
    if ($env:DEEPAGENT_SANDBOX_PUBLIC_KEY) {throw 'Unexpected pre-existing DEEPAGENT_SANDBOX_PUBLIC_KEY'}
    if ($previous.WINDOWS_CERTIFICATE) {
      $env:WINDOWS_CERTIFICATE=$previous.WINDOWS_CERTIFICATE
      $env:WINDOWS_CERTIFICATE_PASSWORD=$previous.WINDOWS_CERTIFICATE_PASSWORD
      $env:WINDOWS_TIMESTAMP_URL=$previous.WINDOWS_TIMESTAMP_URL
    }
    if ($env:WINDOWS_CERTIFICATE) {
      Write-Host 'v4.1 | Using project sandbox signing plus optional Authenticode helper signing.'
    } else {
      Write-Host 'v4.1 | Using project sandbox signing (Ed25519 + SHA-256), no external PFX required.'
    }
    Invoke-Checked pnpm.cmd @('tauri','build','--bundles','nsis')
  } finally {
    $env:WINDOWS_CERTIFICATE=$null
    $env:WINDOWS_CERTIFICATE_PASSWORD=$null
    Pop-Location
  }
  Invoke-Checked node @($layout,'stage',$source,$Version,$stage)
  $package=Join-Path $work 'new.msix'
  Invoke-Checked $make @('pack','/d',$stage,'/p',$package,'/h','SHA256')
  $zip=[IO.Compression.ZipFile]::OpenRead($package)
  try {
    foreach($name in @('AppxManifest.xml','AppxBlockMap.xml','App/deepagent-desktop.exe','App/deepagent.exe','App/resources/sandbox/deepagent-command-runner.exe','App/resources/sandbox/manifest.json')){
      $entry=$zip.GetEntry($name)
      if (!$entry -or !$entry.Length) {throw "Missing MSIX content: $name"}
    }
    $manifestEntry=$zip.GetEntry('AppxManifest.xml')
    $reader=[IO.StreamReader]::new($manifestEntry.Open())
    try { [xml]$packedManifest=$reader.ReadToEnd() } finally { $reader.Dispose() }
    if ($packedManifest.Package.Identity.Name -ne $manifest.Package.Identity.Name -or
        $packedManifest.Package.Identity.Publisher -ne $manifest.Package.Identity.Publisher -or
        $packedManifest.Package.Identity.ProcessorArchitecture -ne 'x64' -or
        $packedManifest.Package.Identity.Version -ne $Version) {
      throw 'Packed AppxManifest identity or version does not match the requested Store package.'
    }
  } finally {$zip.Dispose()}
  [void][IO.Directory]::CreateDirectory($OutDir)
  [IO.File]::Copy($package,$output,$false)
  Write-Host "$Mode | $output"
  Get-FileHash -LiteralPath $output -Algorithm SHA256
} finally {
  foreach ($n in $names) {Set-Item -LiteralPath "Env:$n" -Value $previous[$n]}
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction Continue
}

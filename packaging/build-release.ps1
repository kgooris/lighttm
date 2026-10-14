<#
Builds, signs and packages LightTM:
  <TargetDir>\dist\LightTM\   lighttm.exe, certificate, install/uninstall scripts
  <TargetDir>\dist\LightTM-<version>.zip

  -NoSign                     build an unsigned package
  -PfxPath / -PfxPassword     sign with a PFX file instead of the local certificate store
#>
param(
    [string]$TargetDir = 'C:\dev\cargo-target\lighttm',
    [switch]$NoSign,
    [string]$PfxPath,
    [string]$PfxPassword
)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }

Push-Location $project
try {
    & $cargo build --release --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
} finally { Pop-Location }

$exe = Join-Path $TargetDir 'release\lighttm.exe'
if (-not $NoSign) {
    $signArgs = @{ Path = $exe }
    if ($PfxPath) { $signArgs.PfxPath = $PfxPath; $signArgs.PfxPassword = $PfxPassword }
    & (Join-Path $PSScriptRoot 'sign.ps1') @signArgs
}

$version = (Select-String -Path (Join-Path $project 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$dist = Join-Path $TargetDir 'dist\LightTM'
Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item $exe $dist
foreach ($f in 'install.ps1', 'install.cmd', 'uninstall.ps1', 'uninstall.cmd') {
    Copy-Item (Join-Path $PSScriptRoot $f) $dist
}
if (-not $NoSign) { Copy-Item (Join-Path $PSScriptRoot 'LightTM-CodeSigning.cer') $dist }
$zip = Join-Path $TargetDir "dist\LightTM-$version.zip"
Compress-Archive -Path "$dist\*" -DestinationPath $zip -Force
Write-Host "Package: $dist"
Write-Host "Zip:     $zip"
if ($env:GITHUB_OUTPUT) { "zip=$zip", "exe=$(Join-Path $dist 'lighttm.exe')", "version=$version" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8 }

<#
Signs a file (SHA-256 + RFC 3161 timestamp, so the signature stays valid after
the certificate expires).

  Local:  uses the certificate with -Subject from Cert:\CurrentUser\My
  CI:     -PfxPath / -PfxPassword sign with a PFX file (e.g. from a GitHub secret)
#>
param(
    [Parameter(Mandatory)][string]$Path,
    [string]$Subject = 'CN=LightTM - kristof',
    [string]$PfxPath,
    [string]$PfxPassword,
    [string]$TimestampUrl = 'http://timestamp.digicert.com'
)
$ErrorActionPreference = 'Stop'

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw 'signtool.exe not found (install the Windows SDK / VS Build Tools).' }

if ($PfxPath) {
    $certArgs = @('/f', $PfxPath, '/p', $PfxPassword)
} else {
    $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object { $_.Subject -eq $Subject -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
    if (-not $cert) { throw "No code-signing certificate '$Subject' found. Run new-signing-cert.ps1 first." }
    $certArgs = @('/sha1', $cert.Thumbprint)
}

& $signtool.FullName sign /fd SHA256 @certArgs /tr $TimestampUrl /td SHA256 /d LightTM $Path
if ($LASTEXITCODE -ne 0) {
    Write-Warning 'Timestamp server unreachable; signing without timestamp (signature then expires with the certificate).'
    & $signtool.FullName sign /fd SHA256 @certArgs /d LightTM $Path
    if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
}
Write-Host "Signed $Path"

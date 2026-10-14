<#
Creates (once) the self-signed LightTM code-signing certificate in the current
user's certificate store and exports its public part next to this script.

The certificate is restricted to code signing (EKU) and marked as not a CA, so
trusting it cannot be abused for TLS interception or to issue other certificates.
The private key stays in Cert:\CurrentUser\My. Back it up with -BackupPfx.
#>
param(
    [string]$Subject = 'CN=LightTM - kristof',
    [string]$BackupPfx
)
$ErrorActionPreference = 'Stop'
$cerPath = Join-Path $PSScriptRoot 'LightTM-CodeSigning.cer'

$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object { $_.Subject -eq $Subject -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
if (-not $cert) {
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $Subject -FriendlyName 'LightTM Code Signing' `
        -CertStoreLocation Cert:\CurrentUser\My -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 `
        -KeyExportPolicy Exportable -NotAfter (Get-Date).AddYears(10) `
        -TextExtension @('2.5.29.19={critical}{text}ca=false')
    Write-Host "Created certificate $($cert.Thumbprint)"
} else {
    Write-Host "Using existing certificate $($cert.Thumbprint)"
}

Export-Certificate -Cert $cert -FilePath $cerPath -Type CERT | Out-Null
Write-Host "Public certificate: $cerPath"
Write-Host "Valid until: $($cert.NotAfter)"

if ($BackupPfx) {
    $pw = Read-Host -AsSecureString 'Password for the private key backup'
    Export-PfxCertificate -Cert $cert -FilePath $BackupPfx -Password $pw | Out-Null
    Write-Host "Private key backup written to $BackupPfx (keep it outside shared folders)"
}

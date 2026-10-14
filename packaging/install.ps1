<#
LightTM installer. Run elevated (install.cmd does that).

  - copies lighttm.exe to %ProgramFiles%\LightTM
  - optionally (asked) trusts the LightTM self-signed code-signing certificate on
    this computer (LocalMachine Root + TrustedPublisher), then verifies the signature
  - with -RunAsAdmin: marks the exe "Run this program as an administrator" for all users
    (by default LightTM starts normally and offers "Restart as administrator")
  - creates a Start menu shortcut
#>
param(
    [switch]$RunAsAdmin,
    [switch]$TrustCertificate,
    [switch]$SkipCertificateTrust
)
$ErrorActionPreference = 'Stop'

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this installer as administrator (use install.cmd).'
}

$src = $PSScriptRoot
$dest = Join-Path $env:ProgramFiles 'LightTM'
$exe = Join-Path $dest 'lighttm.exe'
$cerFile = Join-Path $src 'LightTM-CodeSigning.cer'

Get-Process lighttm -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item (Join-Path $src 'lighttm.exe') $exe -Force
Copy-Item (Join-Path $src 'uninstall.ps1'), (Join-Path $src 'uninstall.cmd') $dest -Force

# Optionally trust the self-signed certificate machine-wide so Windows shows
# LightTM as a verified publisher. Asked interactively unless a switch is given.
$cert = $null
if ((Test-Path $cerFile) -and -not $SkipCertificateTrust) {
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $cerFile
    $isCodeSigningOnly = $cert.EnhancedKeyUsageList.ObjectId -contains '1.3.6.1.5.5.7.3.3' -and $cert.EnhancedKeyUsageList.Count -eq 1
    if (-not $isCodeSigningOnly) { throw 'Refusing to trust a certificate that is not restricted to code signing.' }
    $trust = $TrustCertificate
    if (-not $trust) {
        Write-Host ''
        Write-Host "LightTM is signed with a self-signed certificate: $($cert.Subject) ($($cert.Thumbprint))."
        Write-Host 'Trusting it makes Windows show LightTM as a verified publisher. It is restricted to code signing.'
        $trust = (Read-Host 'Trust this certificate on this computer? [y/N]') -match '^(y|j|o|s)'
    }
    if ($trust) {
        Copy-Item $cerFile $dest -Force
        foreach ($store in 'Root', 'TrustedPublisher') {
            Import-Certificate -FilePath $cerFile -CertStoreLocation "Cert:\LocalMachine\$store" | Out-Null
        }
        Write-Host "Trusted certificate $($cert.Thumbprint)"
        $sig = Get-AuthenticodeSignature $exe
        if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
            Write-Warning "Signature check: $($sig.Status) - $($sig.StatusMessage)"
        } else {
            Write-Host 'Signature check: Valid'
        }
    } else {
        $cert = $null
    }
}

# "Run this program as an administrator" (Compatibility tab, all users).
$layers = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers'
New-Item -Path $layers -Force | Out-Null
if (-not $RunAsAdmin) {
    Remove-ItemProperty -Path $layers -Name $exe -ErrorAction SilentlyContinue
} else {
    Set-ItemProperty -Path $layers -Name $exe -Value '~ RUNASADMIN'
}

# Start menu shortcut for all users.
$lnk = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\LightTM.lnk'
$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $exe
$s.WorkingDirectory = $dest
$s.Description = 'Lightweight Task Manager'
$s.Save()

# Uninstall entry in Settings > Apps.
$uninstallKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\LightTM'
New-Item -Path $uninstallKey -Force | Out-Null
$version = (Get-Item $exe).VersionInfo.ProductVersion
Set-ItemProperty $uninstallKey DisplayName 'LightTM'
Set-ItemProperty $uninstallKey DisplayVersion $(if ($version) { $version } else { '0.0.0' })
Set-ItemProperty $uninstallKey Publisher 'LightTM'
Set-ItemProperty $uninstallKey InstallLocation $dest
Set-ItemProperty $uninstallKey DisplayIcon $exe
Set-ItemProperty $uninstallKey UninstallString "`"$(Join-Path $dest 'uninstall.cmd')`""
Set-ItemProperty $uninstallKey NoModify 1 -Type DWord
Set-ItemProperty $uninstallKey NoRepair 1 -Type DWord

Write-Host "LightTM installed to $dest"

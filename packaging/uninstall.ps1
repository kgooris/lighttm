<#
Removes LightTM and everything install.ps1 added, including the certificate trust.
#>
$ErrorActionPreference = 'Stop'
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run the uninstaller as administrator (use uninstall.cmd).'
}

$dest = Join-Path $env:ProgramFiles 'LightTM'
$exe = Join-Path $dest 'lighttm.exe'
$cerFile = Join-Path $dest 'LightTM-CodeSigning.cer'

Get-Process lighttm -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force

if (Test-Path $cerFile) {
    $thumb = (New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $cerFile).Thumbprint
    foreach ($store in 'Root', 'TrustedPublisher') {
        Get-ChildItem "Cert:\LocalMachine\$store" | Where-Object Thumbprint -eq $thumb | Remove-Item
    }
    Write-Host "Removed certificate trust $thumb"
}

Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers' -Name $exe -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\LightTM.lnk') -ErrorAction SilentlyContinue
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\LightTM' -Recurse -ErrorAction SilentlyContinue

# The script lives in the folder being removed; delete it after this process exits.
Start-Process cmd.exe -ArgumentList "/c timeout /t 2 >nul & rmdir /s /q `"$dest`"" -WindowStyle Hidden
Write-Host 'LightTM removed. (User settings remain in HKCU\Software\LightTM.)'

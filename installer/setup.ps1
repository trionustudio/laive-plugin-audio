$ErrorActionPreference = "Stop"
$SourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$InstallDir = Join-Path $env:LOCALAPPDATA "LaiveAudioDriver"

Write-Host "=============================================="
Write-Host "  Instalador - Laive Audio Driver v0.1.0 x64  "
Write-Host "=============================================="

Get-Process -Name "laive-server" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $InstallDir "recordings") | Out-Null

Expand-Archive -Path (Join-Path $SourceDir "payload.zip") -DestinationPath $InstallDir -Force

$RegisterBat = "@echo off`r`npowershell -Command `"Start-Process regsvr32 -ArgumentList '/s \`"%~dp0LaiveAudioASIO.dll\`"' -Verb RunAs -Wait`"`r`n"
Set-Content -Path (Join-Path $InstallDir "Registrar-Driver-ASIO-Admin.bat") -Value $RegisterBat -Encoding ASCII

$WshShell = New-Object -ComObject WScript.Shell
foreach ($lnkPath in @(
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Laive Audio Driver.lnk"),
    (Join-Path $env:USERPROFILE "Desktop\Laive Audio Driver.lnk")
)) {
    $sc = $WshShell.CreateShortcut($lnkPath)
    $sc.TargetPath = "powershell.exe"
    $sc.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$InstallDir\launch-laive.ps1`""
    $sc.WorkingDirectory = $InstallDir
    $sc.Description = "Laive Audio Driver — Mixagem e Supervisorio para OBS / vMix"
    $sc.Save()
}

$UninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LaiveAudioDriver"
New-Item -Path $UninstKey -Force | Out-Null
Set-ItemProperty -Path $UninstKey -Name "DisplayName" -Value "Laive Audio Driver"
Set-ItemProperty -Path $UninstKey -Name "DisplayVersion" -Value "0.1.0"
Set-ItemProperty -Path $UninstKey -Name "Publisher" -Value "Laive Audio"
Set-ItemProperty -Path $UninstKey -Name "InstallLocation" -Value $InstallDir
Set-ItemProperty -Path $UninstKey -Name "UninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$InstallDir\uninstall.ps1`""

Write-Host "Registrando driver Laive Audio ASIO (x64)..."
try {
    Start-Process regsvr32 -ArgumentList "/s `"$InstallDir\LaiveAudioASIO.dll`"" -Verb RunAs -Wait
} catch {
    Write-Host "Registro ASIO ignorado (voce pode rodar Registrar-Driver-ASIO-Admin.bat depois)."
}

# Libera o laive-server no firewall (redes privadas e de dominio): painel remoto (TCP 7320) e Laive Bridge (UDP).
Write-Host "Liberando o Laive no firewall do Windows..."
$FwExe = Join-Path $InstallDir "laive-server.exe"
$FwCmd = "netsh advfirewall firewall delete rule name=`"Laive Audio Driver`" & netsh advfirewall firewall add rule name=`"Laive Audio Driver`" dir=in action=allow program=`"$FwExe`" profile=private,domain enable=yes"
try {
    Start-Process cmd.exe -ArgumentList "/c $FwCmd" -Verb RunAs -Wait -WindowStyle Hidden
} catch {
    Write-Host "Regra de firewall ignorada: o Windows vai perguntar na primeira execucao."
}

# Verifica integracao com OBS Studio (plugin obs-asio)
$ObsExe = "C:\Program Files\obs-studio\bin\64bit\obs64.exe"
$ObsAsio1 = "C:\Program Files\obs-studio\obs-plugins\64bit\obs-asio.dll"
$ObsAsio2 = Join-Path $env:ProgramData "obs-studio\plugins\obs-asio\bin\64bit\obs-asio.dll"
if ((Test-Path $ObsExe) -and -not (Test-Path $ObsAsio1) -and -not (Test-Path $ObsAsio2)) {
    Write-Host ""
    Write-Host "[AVISO] OBS Studio detectado sem o plugin obs-asio." -ForegroundColor Yellow
    Write-Host "  - No vMix Studio, o 'Laive Audio ASIO' ja funciona nativamente."
    Write-Host "  - No OBS Studio, instale o obs-asio (https://github.com/Andersama/obs-asio/releases)"
    Write-Host "    ou use um cabo virtual (VB-Cable) na aba Conexao do Laive."
    Write-Host ""
}

Write-Host "Instalacao concluida! Abrindo Laive Audio Driver..."
Start-Process "powershell.exe" -ArgumentList "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$InstallDir\launch-laive.ps1`""

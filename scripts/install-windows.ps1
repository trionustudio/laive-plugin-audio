$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$InstallDir = Join-Path $env:LOCALAPPDATA "LaiveAudioDriver"
$UiTarget = Join-Path $InstallDir "ui"

Write-Host "Instalando Laive Áudio Driver em: $InstallDir"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path $UiTarget | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $InstallDir "recordings") | Out-Null

# Para instância anterior se estiver rodando
Get-Process -Name "laive-server" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

Copy-Item -Force (Join-Path $ProjectRoot "target\release\laive-server.exe") (Join-Path $InstallDir "laive-server.exe")
Copy-Item -Force (Join-Path $ProjectRoot "target\release\LaiveAudioASIO.dll") (Join-Path $InstallDir "LaiveAudioASIO.dll")
Copy-Item -Force -Recurse (Join-Path $ProjectRoot "ui\dist\*") $UiTarget

# Launcher desktop sem janela preta de terminal (abre o app em modo janela dedicada)
$LauncherPs1 = @'
$InstallDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ServerExe = Join-Path $InstallDir "laive-server.exe"

$running = Get-Process -Name "laive-server" -ErrorAction SilentlyContinue
if (-not $running) {
    Start-Process -FilePath $ServerExe -WorkingDirectory $InstallDir -WindowStyle Hidden
    Start-Sleep -Milliseconds 900
}

$url = "http://localhost:7320"
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$chrome = "${env:ProgramFiles}\Google\Chrome\Application\chrome.exe"

if (Test-Path $edge) {
    Start-Process $edge -ArgumentList "--app=$url"
} elseif (Test-Path $chrome) {
    Start-Process $chrome -ArgumentList "--app=$url"
} else {
    Start-Process $url
}
'@
Set-Content -Path (Join-Path $InstallDir "launch-laive.ps1") -Value $LauncherPs1 -Encoding UTF8

# Script 1-clique com UAC para registrar LaiveAudioASIO.dll no Windows (vMix / obs-asio)
$RegisterBat = @'
@echo off
echo Registrando Laive Audio ASIO (x64) no Windows...
powershell -Command "Start-Process regsvr32 -ArgumentList '/s \"%~dp0LaiveAudioASIO.dll\"' -Verb RunAs -Wait"
echo Concluido! Abra o vMix Studio ou OBS (obs-asio) e selecione "Laive Audio ASIO".
pause
'@
Set-Content -Path (Join-Path $InstallDir "Registrar-Driver-ASIO-Admin.bat") -Value $RegisterBat -Encoding ASCII

# Cria atalhos no Menu Iniciar e na Área de Trabalho
$WshShell = New-Object -ComObject WScript.Shell
$Shortcuts = @(
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Laive Audio Driver.lnk"),
    (Join-Path $env:USERPROFILE "Desktop\Laive Audio Driver.lnk")
)

foreach ($lnkPath in $Shortcuts) {
    $sc = $WshShell.CreateShortcut($lnkPath)
    $sc.TargetPath = "powershell.exe"
    $sc.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$InstallDir\launch-laive.ps1`""
    $sc.WorkingDirectory = $InstallDir
    $sc.Description = "Laive Áudio Driver — Mixagem e Supervisório para OBS / vMix"
    $sc.Save()
}

Write-Host "Instalacao concluida com sucesso!"
Write-Host "Binarios: $InstallDir\laive-server.exe e $InstallDir\LaiveAudioASIO.dll"
Write-Host "Atalho criado no Menu Iniciar e na Area de Trabalho."

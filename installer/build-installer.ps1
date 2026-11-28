$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$DistDir = Join-Path $ProjectRoot "dist"
$StageDir = Join-Path $DistDir "stage"
$PayloadDir = Join-Path $StageDir "payload"
$PayloadZip = Join-Path $StageDir "payload.zip"
$OutExe = Join-Path $DistDir "LaiveAudioDriver-Setup-0.1.0-x64.exe"

if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $PayloadDir "ui") | Out-Null

# Copia artefatos de release e scripts de runtime
Copy-Item -Force (Join-Path $ProjectRoot "target\release\laive-server.exe") (Join-Path $PayloadDir "laive-server.exe")
Copy-Item -Force (Join-Path $ProjectRoot "target\release\LaiveAudioASIO.dll") (Join-Path $PayloadDir "LaiveAudioASIO.dll")
Copy-Item -Force (Join-Path $ProjectRoot "target\release\laive-desktop.exe") (Join-Path $PayloadDir "laive-desktop.exe")
Copy-Item -Force (Join-Path $PSScriptRoot "launch-laive.ps1") (Join-Path $PayloadDir "launch-laive.ps1")
Copy-Item -Force (Join-Path $PSScriptRoot "uninstall.ps1") (Join-Path $PayloadDir "uninstall.ps1")
Copy-Item -Force -Recurse (Join-Path $ProjectRoot "ui\dist\*") (Join-Path $PayloadDir "ui")

# Compacta payload
Compress-Archive -Path (Join-Path $PayloadDir "*") -DestinationPath $PayloadZip -Force

Write-Host "Compilando instalador nativo x64 (laive-installer)..."
Push-Location $ProjectRoot
cargo build --release -p laive-installer
Pop-Location
Copy-Item -Force (Join-Path $ProjectRoot "target\release\laive-installer.exe") $OutExe

if (Test-Path $OutExe) {
    $sizeMb = [math]::Round((Get-Item $OutExe).Length / 1MB, 2)
    Write-Host "SUCESSO! Instalador gerado: $OutExe ($sizeMb MB)"
} else {
    throw "Falha ao gerar o executavel $OutExe"
}

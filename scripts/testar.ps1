# Sobe o Laive Áudio Driver para teste local (sem login, a menos que WORKOS_CLIENT_ID esteja definido).
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot -Parent
Set-Location $raiz
Push-Location ui; npm run build; Pop-Location
cargo build -p laive-server
Write-Host "`nAbra http://localhost:7320" -ForegroundColor Green
.\target\debug\laive-server.exe

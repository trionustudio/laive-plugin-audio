# Compila e inicia o painel no endereço local.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location -LiteralPath $root
try {
    Push-Location ui
    try {
        npm ci
        if ($LASTEXITCODE -ne 0) { throw "Falha no npm ci" }
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "Falha no build do painel" }
    } finally {
        Pop-Location
    }

    cargo build --locked -p laive-server
    if ($LASTEXITCODE -ne 0) { throw "Falha no build do servidor" }
    Write-Host "Abra http://localhost:7320 e escolha a entrada de áudio. A simulação é opcional."
    & .\target\debug\laive-server.exe
    if ($LASTEXITCODE -ne 0) { throw "O servidor encerrou com erro" }
} finally {
    Pop-Location
}

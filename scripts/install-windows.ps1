[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$build = Join-Path $projectRoot 'installer\build-installer.ps1'
& $build

Push-Location -LiteralPath $projectRoot
try {
    $metadata = & cargo metadata --no-deps --locked --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Falha ao ler metadados do Cargo.' }
    $version = (($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'laive-server').version
    $installer = Join-Path $projectRoot "dist\windows\LaiveAudioDriver-Setup-$version-x64.exe"
    $process = Start-Process -FilePath $installer -PassThru -Wait
    if ($process.ExitCode -ne 0) {
        throw "Instalador terminou com código $($process.ExitCode)."
    }
} finally {
    Pop-Location
}

$InstallDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$Desktop = Join-Path $InstallDir "laive-desktop.exe"

# Janela propria sem barra de titulo do sistema; ela mesma sobe o laive-server se preciso.
if (Test-Path $Desktop) {
    Start-Process -FilePath $Desktop -WorkingDirectory $InstallDir
    return
}

# Fallback: servidor + janela do navegador.
$ServerExe = Join-Path $InstallDir "laive-server.exe"
if (-not (Get-Process -Name "laive-server" -ErrorAction SilentlyContinue)) {
    Start-Process -FilePath $ServerExe -WorkingDirectory $InstallDir -WindowStyle Hidden
    Start-Sleep -Milliseconds 900
}
$url = "http://localhost:7320"
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
if (Test-Path $edge) { Start-Process $edge -ArgumentList "--app=$url" } else { Start-Process $url }

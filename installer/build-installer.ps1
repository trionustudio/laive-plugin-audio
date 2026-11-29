[CmdletBinding()]
param(
    [string]$OutputDirectory = '',
    [string]$ExpectedVersion = '',
    [switch]$RequireSigning
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
if (!$OutputDirectory) {
    $OutputDirectory = Join-Path $projectRoot 'dist\windows'
}
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)

$inno = Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
if (!$inno) {
    $inno = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
}
if (!(Test-Path -LiteralPath $inno -PathType Leaf)) {
    throw 'Inno Setup 6.3 ou mais recente é necessário.'
}

$thumbprint = $env:LAIVE_WINDOWS_CERT_THUMBPRINT
if ($RequireSigning -and !$thumbprint) {
    throw 'Defina LAIVE_WINDOWS_CERT_THUMBPRINT com um certificado de assinatura de código no repositório CurrentUser\My.'
}
if ($thumbprint -and $thumbprint -notmatch '^[A-Fa-f0-9]{40}$') {
    throw 'LAIVE_WINDOWS_CERT_THUMBPRINT inválido.'
}

$stageParent = Join-Path $projectRoot 'dist\stage'
$stage = Join-Path $stageParent ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage -Force | Out-Null
$stageParent = (Resolve-Path -LiteralPath $stageParent).ProviderPath
$stage = (Resolve-Path -LiteralPath $stage).ProviderPath
if (![string]::Equals([IO.Path]::GetDirectoryName($stage), $stageParent, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Pasta de staging fora do diretório esperado.'
}

Push-Location -LiteralPath $projectRoot
try {
    $metadataJson = & cargo metadata --no-deps --locked --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Falha ao ler metadados do Cargo.' }
    $metadata = $metadataJson | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'laive-server').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Versão de release inválida: $version" }
    if ($ExpectedVersion -and $ExpectedVersion -ne $version) {
        throw "A tag $ExpectedVersion diverge da versão $version do Cargo."
    }

    Push-Location -LiteralPath (Join-Path $projectRoot 'ui')
    try {
        & npm ci
        if ($LASTEXITCODE -ne 0) { throw 'Falha ao instalar a UI.' }
        & npm run build
        if ($LASTEXITCODE -ne 0) { throw 'Falha no build da UI.' }
    } finally {
        Pop-Location
    }

    $target = 'x86_64-pc-windows-msvc'
    & cargo build --release --locked --target $target -p laive-server -p laive-asio-win -p laive-desktop
    if ($LASTEXITCODE -ne 0) { throw 'Falha no build dos binários Windows.' }
    $buildDir = Join-Path $metadata.target_directory "$target\release"
    foreach ($file in 'laive-server.exe', 'laive-desktop.exe', 'LaiveAudioASIO.dll') {
        Copy-Item -LiteralPath (Join-Path $buildDir $file) -Destination $stage
    }

    $compilerArgs = @(
        "/DAppVersion=$version",
        "/DPayloadDir=$stage",
        "/O$stage"
    )
    if ($thumbprint) {
        $signTool = Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
        if (!$signTool) {
            $sdkBin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
            $signTool = Get-ChildItem -LiteralPath $sdkBin -Directory |
                Sort-Object Name -Descending |
                ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
                Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
                Select-Object -First 1
        }
        if (!$signTool) { throw 'SignTool (Windows SDK) não encontrado.' }
        $timestamp = 'http://timestamp.digicert.com'
        foreach ($file in 'laive-server.exe', 'laive-desktop.exe', 'LaiveAudioASIO.dll') {
            & $signTool sign /sha1 $thumbprint /fd SHA256 /td SHA256 /tr $timestamp (Join-Path $stage $file)
            if ($LASTEXITCODE -ne 0) { throw "Falha ao assinar $file." }
        }
        $signatureCommand = '/Slaive_windows_release=$q{0}$q sign /sha1 {1} /fd SHA256 /td SHA256 /tr {2} $f' -f $signTool, $thumbprint, $timestamp
        $compilerArgs += '/DSignBuild', $signatureCommand
    }

    & $inno @compilerArgs (Join-Path $PSScriptRoot 'LaiveAudioDriver.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Falha ao compilar o instalador Inno Setup.' }

    $filename = "LaiveAudioDriver-Setup-$version-x64.exe"
    $setupFile = Join-Path $stage $filename
    if ($thumbprint) {
        foreach ($file in 'laive-server.exe', 'laive-desktop.exe', 'LaiveAudioASIO.dll', $filename) {
            & $signTool verify /pa /tw (Join-Path $stage $file)
            if ($LASTEXITCODE -ne 0) { throw "Falha ao verificar a assinatura de $file." }
        }
    }

    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    Copy-Item -LiteralPath $setupFile -Destination $OutputDirectory -Force
    Write-Host "Instalador gerado em $(Join-Path $OutputDirectory $filename)"
} finally {
    Pop-Location
    Remove-Item -LiteralPath $stage -Recurse -Force
}

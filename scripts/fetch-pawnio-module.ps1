# Fetch only the signed i801 module from the upstream LGPL-2.1-or-later release.
param([string]$Destination = (Get-Location).Path)
$ErrorActionPreference = 'Stop'
$archive = Join-Path ([IO.Path]::GetTempPath()) ("pawnio-" + [guid]::NewGuid() + '.zip')
$uri = 'https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip'
try {
    Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $archive
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne '09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d') {
        throw 'Unexpected PawnIO.Modules archive SHA-256'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $dir = New-Item -ItemType Directory -Force -Path $Destination
        $path = Join-Path $dir.FullName 'SmbusI801.bin'
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('SmbusI801.bin'), $path, $true)
        Write-Host "Installed $path"
    } finally {
        $zip.Dispose()
    }
} finally {
    Remove-Item -LiteralPath $archive -Force -ErrorAction SilentlyContinue
}

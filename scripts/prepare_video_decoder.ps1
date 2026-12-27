[CmdletBinding()]
param([Parameter(Mandatory)][string]$Destination,[switch]$Offline)
$ErrorActionPreference = 'Stop'
$cache = Join-Path (Split-Path $PSScriptRoot -Parent) 'build/ffmpeg-win64.zip'
$sha = '02fa47c83703c37df6bfe4896aab339013f62bf02c5ebf2dce6da56af04ffc0a'
$decoder = Get-Content -LiteralPath "$PSScriptRoot/windows_decoder.json" -Raw | ConvertFrom-Json
$exeHash = $decoder.sha256
$url = 'https://files.pythonhosted.org/packages/2c/c6/fa760e12a2483469e2bf5058c5faff664acf66cadb4df2ad6205b016a73d/imageio_ffmpeg-0.6.0-py3-none-win_amd64.whl'
if (!(Test-Path $cache) -or (Get-FileHash $cache).Hash -ne $sha) {
    if ($Offline) { throw "Missing verified video decoder archive $cache" }
    New-Item -ItemType Directory -Force -Path (Split-Path $cache) | Out-Null
    Invoke-WebRequest $url -OutFile $cache
    if ((Get-FileHash $cache).Hash -ne $sha) { throw 'Video decoder archive checksum mismatch' }
}
New-Item -ItemType Directory -Force -Path $Destination | Out-Null
$target = Join-Path $Destination (Split-Path -Leaf $decoder.path)
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($cache)
try {
    $entry = $archive.GetEntry('imageio_ffmpeg/binaries/ffmpeg-win-x86_64-v7.1.exe')
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$target,$true)
} finally { $archive.Dispose() }
if ((Get-FileHash $target).Hash -ne $exeHash) { throw 'Video decoder checksum mismatch' }
Copy-Item (Join-Path $PSScriptRoot '../Docs/video-decoder.md') -Destination $Destination

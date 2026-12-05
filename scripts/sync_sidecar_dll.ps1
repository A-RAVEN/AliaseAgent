param([string]$SourceDirectory)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $SourceDirectory) {
    $built = @('sidecar/build/windows/Debug', 'build/windows/x64/runner/Debug') |
        ForEach-Object { Get-Item -LiteralPath (Join-Path $root "$_/sidecar.dll") -ErrorAction SilentlyContinue } |
        Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
    if (-not $built) { throw 'Build the Debug sidecar first.' }
    $SourceDirectory = $built.DirectoryName
}
$sidecar = Get-Item -LiteralPath (Join-Path $SourceDirectory 'sidecar.dll')
$deps = @(Get-ChildItem -LiteralPath $SourceDirectory -File | Where-Object { $_.Name -match '^(libcurl.*|zlib.*)\.dll$' })
if (-not ($deps.Name -like 'libcurl*') -or -not ($deps.Name -like 'zlib*')) { throw "Missing sidecar dependencies in $SourceDirectory" }
$files = @($sidecar) + $deps | Sort-Object Name
$native = Join-Path $root 'build/dev-native'
[void][IO.Directory]::CreateDirectory($native)
$stage = [IO.Directory]::CreateDirectory((Join-Path $native ([guid]::NewGuid().ToString('N'))))
try {
    $signature = foreach ($file in $files) {
        $copy = Join-Path $stage.FullName $file.Name
        [IO.File]::Copy($file.FullName, $copy)
        $hash = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($copy)
        try { $file.Name + '=' + [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $hash.Dispose() }
    }
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $digest = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes(($signature -join "`n")))).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }
    $version = Join-Path $native $digest
    if (-not [IO.Directory]::Exists($version)) {
        try { [IO.Directory]::Move($stage.FullName, $version) }
        catch [IO.IOException] { if (-not [IO.Directory]::Exists($version)) { throw } }
    }
    $pointer = Join-Path $native 'current.txt'
    $pending = Join-Path $native ([guid]::NewGuid().ToString('N') + '.txt')
    try {
        [IO.File]::WriteAllText($pending, $digest, [Text.Encoding]::ASCII)
        try { [IO.File]::Move($pending, $pointer) }
        catch [IO.IOException] {
            if (-not [IO.File]::Exists($pointer)) { throw }
            # Windows PowerShell binds $null to an empty backup path. Use a real name.
            $previous = "$pending.previous"
            try { [IO.File]::Replace($pending, $pointer, $previous) }
            finally { [IO.File]::Delete($previous) }
        }
    } finally { [IO.File]::Delete($pending) }
    Write-Output "Development sidecar: $version"
} finally {
    if ($stage.Parent.FullName -eq [IO.Path]::GetFullPath($native) -and $stage.Exists) {
        [IO.Directory]::Delete($stage.FullName, $true)
    }
}

param([string]$SourceDirectory, [string]$ProgramRoot)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $SourceDirectory) {
    $SourceDirectory = Join-Path $root 'sidecar/build/windows/Release'
}
$sidecar = Get-Item -LiteralPath (Join-Path $SourceDirectory 'sidecar.dll')
$deps = @(Get-ChildItem -LiteralPath $SourceDirectory -File | Where-Object { $_.Name -match '^(libcurl.*|zlib.*)\.dll$' })
if (-not ($deps.Name -like 'libcurl*') -or -not ($deps.Name -like 'zlib*')) { throw "Missing sidecar dependencies in $SourceDirectory" }
$files = @($sidecar) + $deps | Sort-Object Name
if (!$ProgramRoot) { $ProgramRoot = $root }
$native = Join-Path $ProgramRoot 'build/dev-native'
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
    if ((Get-Item -LiteralPath $version).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Linked native bundle: $version"
    }
    foreach ($file in $files) {
        $selected = Get-Item -LiteralPath (Join-Path $version $file.Name)
        if (($selected.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $selected.FullName).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
            throw "Native bundle mismatch: $($selected.FullName)"
        }
    }
    # Probe exactly the immutable bundle selected below. Never resolve its
    # dependencies through the current directory or the caller's PATH.
    if (!('AliasAgent.DevLibrary' -as [type])) {
        Add-Type @'
using System;
using System.Runtime.InteropServices;
namespace AliasAgent {
    public static class DevLibrary {
        [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)]
        public static extern IntPtr LoadLibraryEx(string name, IntPtr file, uint flags);
        [DllImport("kernel32", ExactSpelling=true, SetLastError=true)]
        public static extern IntPtr GetProcAddress(IntPtr module, string name);
        [DllImport("kernel32")]
        public static extern bool FreeLibrary(IntPtr module);
    }
}
'@
    }
    $path = Join-Path $version 'sidecar.dll'
    $handle = [AliasAgent.DevLibrary]::LoadLibraryEx($path, [IntPtr]::Zero, 0x900)
    if ($handle -eq [IntPtr]::Zero) {
        $code = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        throw "Cannot load $path with its local dependencies (Win32 $code)."
    }
    try {
        foreach ($symbol in 'create_gateway_transport','destroy_gateway_transport','cancel_gateway_transport','send_message_with_userdata','send_message_with_userdata_v2') {
            if ([AliasAgent.DevLibrary]::GetProcAddress($handle,$symbol) -eq [IntPtr]::Zero) {
                throw "Missing export $symbol in $path"
            }
        }
    } finally { [void][AliasAgent.DevLibrary]::FreeLibrary($handle) }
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

# Development shells look up optional browser and fetch tools under their own
# program root. A missing worker changes the tool catalogue for saved templates.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$ProgramRoot)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$root = (Get-Item -LiteralPath $ProgramRoot).FullName
if ($root -eq $repo) { return }
$prefix = (Join-Path $repo 'build') + [IO.Path]::DirectorySeparatorChar
if (!$root.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
    (Test-Path -LiteralPath "$root/release-manifest.json")) { throw 'Expected an isolated development build.' }
for ($dir = $root; $dir -ne $repo; $dir = Split-Path -Parent $dir) {
    if ((Get-Item -LiteralPath $dir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Linked program directory: $dir"
    }
}
$dest = Join-Path $root 'scripts'
if (!(Test-Path -LiteralPath $dest)) { [void][IO.Directory]::CreateDirectory($dest) }
if ((Get-Item -LiteralPath $dest -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "Linked script directory: $dest"
}
foreach ($file in 'browser_worker.py','fetch_worker.py','requirements.txt') {
    $source = Join-Path $PSScriptRoot $file
    $target = Join-Path $dest $file
    if (!(Test-Path -LiteralPath $target)) { [IO.File]::Copy($source, $target) }
    if (((Get-Item -LiteralPath $target -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $target).Hash) {
        throw "Unexpected worker in isolated desktop build: $target"
    }
}

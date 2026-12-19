# Resolve the source checkout's selected native bundle once. Isolated desktop
# builds receive real files under their own program root, never a Web junction.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ProgramRoot,
    [Parameter(Mandatory)][string]$WebBuild
)
$ErrorActionPreference = 'Stop'
$repo = (Get-Item -LiteralPath (Split-Path -Parent $PSScriptRoot)).FullName
$root = (Get-Item -LiteralPath $ProgramRoot).FullName
$web = (Get-Item -LiteralPath $WebBuild).FullName
$dist = Join-Path $root 'web/dist'
$native = Join-Path $repo 'build/dev-native'
function Assert-DesktopDirectory([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a physical directory: $Path"
    }
}
if ($root -ne $repo) {
    $prefix = (Join-Path $repo 'build') + [IO.Path]::DirectorySeparatorChar
    if (!$root.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        (Test-Path -LiteralPath (Join-Path $root 'release-manifest.json'))) {
        throw 'Isolated source builds must be under build/ and separate from a release.'
    }
    for ($parent = $root; $parent -ne $repo; $parent = Split-Path -Parent $parent) {
        Assert-DesktopDirectory $parent
    }
}
Assert-DesktopDirectory (Join-Path $root 'web')
Assert-DesktopDirectory $web
& "$PSScriptRoot/prepare_desktop_workers.ps1" -ProgramRoot $root
foreach ($required in 'rust/core-host/Cargo.toml','web/package.json','rust/core-host/target/debug/aliasagent-core.exe') {
    if (!(Test-Path -LiteralPath (Join-Path $root $required) -PathType Leaf)) { throw "Missing $required in $root" }
}
$pointer = Join-Path $native 'current.txt'
if (!(Test-Path -LiteralPath $pointer -PathType Leaf)) {
    & (Join-Path $PSScriptRoot 'sync_sidecar_dll.ps1')
}
$version = [IO.File]::ReadAllText($pointer).Trim()
if ($version -notmatch '\A[0-9a-f]{64}\z') { throw "Invalid native selection: $pointer" }
$bundle = Join-Path $native $version
Assert-DesktopDirectory $bundle
foreach ($dll in 'sidecar.dll','libcurl.dll','zlib1.dll') {
    $file = Get-Item -LiteralPath (Join-Path $bundle $dll)
    if (!$file.Length -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Invalid native dependency: $dll"
    }
}
if ($root -ne $repo) {
    $build = Join-Path $root 'build'
    if (!(Test-Path -LiteralPath $build)) { [void][IO.Directory]::CreateDirectory($build) }
    Assert-DesktopDirectory $build
    $target = Join-Path $build 'dev-native'
    if (Test-Path -LiteralPath $target) { Assert-DesktopDirectory $target }
    & (Join-Path $PSScriptRoot 'sync_sidecar_dll.ps1') -SourceDirectory $bundle -ProgramRoot $root
    if ([IO.File]::ReadAllText((Join-Path $target 'current.txt')).Trim() -ne $version) {
        throw 'Isolated native selection differs from the source build.'
    }
}
if (!(Test-Path -LiteralPath (Join-Path $web 'index.html') -PathType Leaf)) { throw "No Web entry in $web" }
if (Get-ChildItem -LiteralPath $web -Recurse -Force -Attributes ReparsePoint) { throw "Linked Web inputs in $web" }
if ($web -ne $dist) {
    if ($root -eq $repo) { throw 'Do not replace the checkout Web build.' }
    $old = Get-Item -LiteralPath $dist -Force -ErrorAction SilentlyContinue
    if ($old -and !$old.LinkType) {
        Assert-DesktopDirectory $dist
        if (Get-ChildItem -LiteralPath $dist -Recurse -Force -Attributes ReparsePoint) { throw "Linked Web outputs in $dist" }
        foreach ($file in Get-ChildItem -LiteralPath $web -Recurse -File -Force) {
            $copy = Join-Path $dist $file.FullName.Substring($web.Length + 1)
            if (!(Test-Path -LiteralPath $copy -PathType Leaf) -or
                (Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
                throw "Different Web build already present in $dist. Use a fresh isolated output directory."
            }
        }
        Write-Output "Verified existing desktop assets: $version / $dist"
        return
    }
    if ($old -and ($old.LinkType -ne 'Junction' -or $old.Target -ne $web)) {
        throw "Refusing to overwrite an unrelated Web build: $dist"
    }
    $stage = Join-Path $root ('web/dist-' + [guid]::NewGuid().ToString('N'))
    Copy-Item -LiteralPath $web -Destination $stage -Recurse
    foreach ($file in Get-ChildItem -LiteralPath $web -Recurse -File -Force) {
        $copy = Join-Path $stage $file.FullName.Substring($web.Length + 1)
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
            throw "Web copy mismatch: $copy"
        }
    }
    # Delete only the junction itself, after checking its target. No recursive deletion.
    if ($old) { $old.Delete() }
    [IO.Directory]::Move($stage, $dist)
}
Assert-DesktopDirectory $dist
Write-Output "Desktop assets ready: $version / $dist"

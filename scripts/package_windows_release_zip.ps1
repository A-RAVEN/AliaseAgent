[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ProgramRoot,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$VerifyRoundTrip,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$gate = Join-Path $PSScriptRoot 'test_windows_release.ps1'
$semverPattern = '\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z'

function Get-NormalizedDirectoryPath([string]$Path) {
    $full = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path))
    if ($full.Length -gt 3) { $full = $full.TrimEnd('\', '/') }
    return $full
}

function Get-PathSha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

$rootItem = Get-Item -LiteralPath $ProgramRoot
if (!$rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw "Release root is not a normal directory: $ProgramRoot"
}
$rootFull = Get-NormalizedDirectoryPath $rootItem.FullName
$outFull = Get-NormalizedDirectoryPath $OutputDirectory

# The archive never writes into the verified release tree, so a matching or
# nested output directory is rejected before anything is created.
$rootCompare = $rootFull.TrimEnd('\')
$outCompare = $outFull.TrimEnd('\')
if ($outCompare -ieq $rootCompare -or $outCompare.StartsWith($rootCompare + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw "-OutputDirectory must be outside -ProgramRoot: $OutputDirectory"
}
if (Test-Path -LiteralPath $outFull) {
    $existingOutput = Get-Item -LiteralPath $outFull -Force
    if (!$existingOutput.PSIsContainer -or ($existingOutput.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Output path is not a normal directory: $outFull"
    }
}

$manifestFile = Join-Path $rootFull 'release-manifest.json'
if (!(Test-Path -LiteralPath $manifestFile -PathType Leaf)) {
    throw "Missing release-manifest.json: $manifestFile"
}
try {
    $manifest = Get-Content -LiteralPath $manifestFile -Raw | ConvertFrom-Json
} catch {
    throw "Cannot parse release-manifest.json: $($_.Exception.Message)"
}
$versionProperty = $manifest.PSObject.Properties['version']
if ($null -eq $versionProperty -or $versionProperty.Value -isnot [string]) {
    throw 'release-manifest.json does not declare a version string.'
}
$version = $versionProperty.Value
if ($version -cnotmatch $semverPattern) {
    throw "release-manifest.json declares an invalid version: $version"
}
$directoryName = "AliasAgent-$version-win-x64"
if ((Split-Path -Leaf $rootFull) -ine $directoryName) {
    throw "Release directory must be named $directoryName to match release-manifest.json."
}

$zipName = "$directoryName.zip"
$shaName = "$zipName.sha256"
$hashesName = "$directoryName-hashes.json"
$zipPath = Join-Path $outFull $zipName
$shaPath = Join-Path $outFull $shaName
$hashesPath = Join-Path $outFull $hashesName

if (Test-Path -LiteralPath $outFull) {
    $conflicts = @(@($zipPath, $shaPath, $hashesPath) | Where-Object { Test-Path -LiteralPath $_ })
    if ($conflicts.Count -gt 0 -and !$Force) {
        throw "Output already exists: $($conflicts -join '; '). Pass -Force to overwrite."
    }
    foreach ($conflict in $conflicts) {
        if (Test-Path -LiteralPath $conflict -PathType Container) {
            throw "Output path is a directory and cannot be replaced: $conflict"
        }
    }
}

# Manifest validation is the gate: nothing is produced for a stale or damaged tree.
try {
    $null = & $gate -ProgramRoot $rootFull
} catch {
    throw "Release directory failed verification: $($_.Exception.Message)"
}

$manifestSha256 = Get-PathSha256 $manifestFile
$cliFile = Join-Path $rootFull 'aliasagent.exe'
if (!(Test-Path -LiteralPath $cliFile -PathType Leaf)) { throw "Missing aliasagent.exe: $cliFile" }
$cliSha256 = Get-PathSha256 $cliFile

$filesProperty = $manifest.PSObject.Properties['files']
if ($null -eq $filesProperty) { throw 'release-manifest.json lists no files.' }
$manifestFiles = @($filesProperty.Value)
if ($manifestFiles.Count -eq 0) { throw 'release-manifest.json lists no files.' }
$fileCount = $manifestFiles.Count

$relativePaths = [System.Collections.Generic.List[string]]::new()
$seenPaths = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($entry in $manifestFiles) {
    $pathProperty = $entry.PSObject.Properties['path']
    if ($null -eq $pathProperty -or $pathProperty.Value -isnot [string]) {
        throw 'release-manifest.json contains a file entry without a path.'
    }
    if ($seenPaths.Add($pathProperty.Value)) {
        $relativePaths.Add($pathProperty.Value)
    }
}
if ($seenPaths.Add('release-manifest.json')) {
    $relativePaths.Add('release-manifest.json')
}
$relativePaths.Sort([StringComparer]::Ordinal)
$expectedEntryCount = $relativePaths.Count

$createdOutput = $false
if (!(Test-Path -LiteralPath $outFull)) {
    $null = New-Item -ItemType Directory -Path $outFull -Force
    $createdOutput = $true
}
$suffix = '.' + [guid]::NewGuid().ToString('N') + '.tmp'
$tempZip = Join-Path $outFull ('.' + $zipName + $suffix)
$tempSha = Join-Path $outFull ('.' + $shaName + $suffix)
$tempHashes = Join-Path $outFull ('.' + $hashesName + $suffix)
$tempFiles = @($tempZip, $tempSha, $tempHashes)
$scratch = $null
$scratchLeaf = $null
$tempParent = $null
$zipSha256 = $null
$completed = $false

try {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Add-Type -AssemblyName System.IO.Compression
    $writtenEntries = 0
    $archive = [System.IO.Compression.ZipFile]::Open($tempZip, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($relativePath in $relativePaths) {
            $sourceFile = Join-Path $rootFull ($relativePath.Replace('/', '\'))
            if (!(Test-Path -LiteralPath $sourceFile -PathType Leaf)) {
                throw "Missing release file: $relativePath"
            }
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $sourceFile, "$directoryName/$relativePath", [System.IO.Compression.CompressionLevel]::Optimal)
            $writtenEntries++
        }
    } finally { $archive.Dispose() }
    if ($writtenEntries -ne $expectedEntryCount) {
        throw "Written ZIP entry count $writtenEntries does not match expected entry count $expectedEntryCount."
    }
    $verifyArchive = [System.IO.Compression.ZipFile]::OpenRead($tempZip)
    try {
        if ($verifyArchive.Entries.Count -ne $expectedEntryCount) {
            throw "ZIP entry count $($verifyArchive.Entries.Count) does not match expected entry count $expectedEntryCount."
        }
    } finally { $verifyArchive.Dispose() }

    $zipSha256 = Get-PathSha256 $tempZip

    $utf8 = [System.Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText($tempSha, "$zipSha256  $zipName`n", $utf8)
    $hashes = [ordered]@{
        version = $version
        directoryName = $directoryName
        zipFile = $zipName
        zipSha256 = $zipSha256
        manifestSha256 = $manifestSha256
        cliSha256 = $cliSha256
        fileCount = $fileCount
    }
    $hashesJson = (($hashes | ConvertTo-Json -Depth 3) -replace "`r`n", "`n") + "`n"
    [IO.File]::WriteAllText($tempHashes, $hashesJson, $utf8)

    if ($VerifyRoundTrip) {
        $tempParent = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName.TrimEnd('\')
        $scratchLeaf = 'aliasagent-package-verify-' + [guid]::NewGuid().ToString('N')
        $scratch = (New-Item -Path (Join-Path $tempParent $scratchLeaf) -ItemType Directory).FullName
        [System.IO.Compression.ZipFile]::ExtractToDirectory($tempZip, $scratch)
        $topEntries = @(Get-ChildItem -LiteralPath $scratch -Force)
        if ($topEntries.Count -ne 1 -or !$topEntries[0].PSIsContainer -or $topEntries[0].Name -cne $directoryName) {
            throw "Round-trip extraction must contain only the top-level directory $directoryName."
        }
        $extracted = Join-Path $scratch $directoryName
        try {
            $null = & $gate -ProgramRoot $extracted -ExpectedManifestSha256 $manifestSha256 -ExpectedCliSha256 $cliSha256
        } catch {
            throw "Round-trip verification failed: $($_.Exception.Message)"
        }
    }

    foreach ($pair in @(@($tempZip, $zipPath), @($tempSha, $shaPath), @($tempHashes, $hashesPath))) {
        if (Test-Path -LiteralPath $pair[1]) {
            if (!$Force) { throw "Output already exists: $($pair[1])" }
            Remove-Item -LiteralPath $pair[1] -Force
        }
        [IO.File]::Move($pair[0], $pair[1])
    }
    $completed = $true
} finally {
    foreach ($tempFile in $tempFiles) {
        if (Test-Path -LiteralPath $tempFile) { Remove-Item -LiteralPath $tempFile -Force }
    }
    if ($scratch) {
        $scratchItem = Get-Item -LiteralPath $scratch -Force -ErrorAction SilentlyContinue
        if ($scratchItem -and $scratchItem.Parent.FullName -eq $tempParent -and $scratchItem.Name -eq $scratchLeaf -and
            !($scratchItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Remove-Item -LiteralPath $scratchItem.FullName -Recurse -Force
        }
    }
    if (!$completed -and $createdOutput -and (Test-Path -LiteralPath $outFull)) {
        $outputItem = Get-Item -LiteralPath $outFull -Force
        if ($outputItem.PSIsContainer -and @(Get-ChildItem -LiteralPath $outFull -Force).Count -eq 0) {
            Remove-Item -LiteralPath $outFull -Force
        }
    }
}

[ordered]@{
    version = $version
    directoryName = $directoryName
    zipFile = $zipName
    sha256File = $shaName
    hashesFile = $hashesName
    zipSha256 = $zipSha256
    manifestSha256 = $manifestSha256
    cliSha256 = $cliSha256
    fileCount = $fileCount
    verifyRoundTrip = [bool]$VerifyRoundTrip
} | ConvertTo-Json -Depth 3

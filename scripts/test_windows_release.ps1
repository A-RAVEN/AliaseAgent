[CmdletBinding(DefaultParameterSetName='Inventory')]
param(
    [Parameter(Mandatory)][string]$ProgramRoot,
    [switch]$RequireRust,
    [switch]$NativeRust,
    [Parameter(Mandatory, ParameterSetName='Accepted')][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedManifestSha256,
    [Parameter(Mandatory, ParameterSetName='Accepted')][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedCliSha256
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$rootItem = Get-Item -LiteralPath $ProgramRoot
if (!$rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw "Release root is not a normal directory: $ProgramRoot"
}
$rootPath = $rootItem.FullName
$manifestFile = Join-Path $rootPath 'release-manifest.json'
if ($PSCmdlet.ParameterSetName -eq 'Accepted') {
    foreach ($entry in @{'release-manifest.json' = $ExpectedManifestSha256; 'aliasagent.exe' = $ExpectedCliSha256}.GetEnumerator()) {
        if ((Get-FileHash -LiteralPath (Join-Path $rootPath $entry.Key) -Algorithm SHA256).Hash -ne $entry.Value) {
            throw "File differs from accepted candidate: $($entry.Key)"
        }
    }
}
$manifest = Get-Content -LiteralPath $manifestFile -Raw | ConvertFrom-Json
$rustHost = 'core/aliasagent-core.exe'
$rustWorker = 'core/aliasagent-worker.exe'
$nativeProperty = $manifest.PSObject.Properties['nativeRust']
$isNative = $null -ne $nativeProperty
if ($isNative) {
    if ($nativeProperty.Value -isnot [bool] -or !$nativeProperty.Value) {
        throw 'nativeRust must be the boolean true.'
    }
    foreach ($key in @('core', 'runtime', 'dartVersion')) {
        if ($null -ne $manifest.PSObject.Properties[$key]) {
            throw "Unexpected legacy field in native manifest: $key"
        }
    }
} elseif ($NativeRust -or $null -ne $manifest.PSObject.Properties['worker'] -or
          (Test-Path -LiteralPath (Join-Path $rootPath $rustWorker))) {
    throw 'Native release must declare nativeRust = true.'
}
$transport = $manifest.PSObject.Properties['transport']
$hostEntry = $manifest.PSObject.Properties['host']
$usesRust = $null -ne $transport
if ($usesRust) {
    if ($transport.Value -isnot [string] -or $transport.Value -cne 'rust' -or
        $null -eq $hostEntry -or $hostEntry.Value -isnot [string] -or $hostEntry.Value -cne $rustHost) {
        throw 'Expected transport = rust and host = core/aliasagent-core.exe.'
    }
} elseif ($RequireRust -or $isNative -or $null -ne $hostEntry -or (Test-Path -LiteralPath (Join-Path $rootPath $rustHost))) {
    throw 'Rust release must declare transport = rust.'
}
$requiredEntries = @{
    architecture = 'win-x64'
    shell = 'AliasAgent.Desktop.exe'
    cli = 'aliasagent.exe'
    webRoot = 'web/dist'
}
if ($isNative) {
    $requiredEntries['worker'] = $rustWorker
} else {
    $requiredEntries['runtime'] = 'core/dartvm.exe'
    $requiredEntries['core'] = 'core/alias_agent_core.dill'
}
if ($manifest.version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z') {
    throw 'Invalid release version.'
}
foreach ($entry in $requiredEntries.GetEnumerator()) {
    $property = $manifest.PSObject.Properties[$entry.Key]
    if ($null -eq $property -or $property.Value -isnot [string] -or $property.Value -cne $entry.Value) {
        throw "Expected release manifest entry $($entry.Key) = $($entry.Value)."
    }
}

$listed = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($file in $manifest.files) {
    $relativePath = [string]$file.path
    if ($relativePath -notmatch '\A[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*\z' -or
        $relativePath -match '(^|/)\.{1,2}(/|$)' -or $relativePath -match '\.(/|$)' -or
        $file.sha256 -notmatch '\A[0-9a-f]{64}\z' -or !$listed.Add($relativePath)) {
        throw "Invalid manifest file entry: $relativePath"
    }
    $fullPath = $rootPath
    foreach ($segment in $relativePath.Split('/')) {
        $fullPath = Join-Path $fullPath $segment
        $part = Get-Item -LiteralPath $fullPath -ErrorAction SilentlyContinue
        if (!$part) { throw "Missing release file: $relativePath" }
        if ($part.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Linked release file: $relativePath" }
    }
    if ($part.PSIsContainer) { throw "Expected release file: $relativePath" }
    if ((Get-FileHash -LiteralPath $fullPath -Algorithm SHA256).Hash -ne $file.sha256) {
        throw "Mismatched release file: $relativePath"
    }
}
if (!$usesRust -and $listed.Contains($rustHost)) {
    throw 'Rust release must declare transport = rust.'
}

$requiredFiles = @(
    $manifest.shell, $manifest.cli, "$($manifest.webRoot)/index.html", 'WebView2Loader.dll',
    'native/sidecar.dll', 'native/libcurl.dll', 'native/zlib1.dll',
    'native/msvcp140.dll', 'native/vcruntime140.dll', 'native/vcruntime140_1.dll',
    'scripts/browser_worker.py', 'scripts/fetch_worker.py', 'scripts/requirements.txt', 'tools/rg.exe'
)
if ($isNative) {
    $requiredFiles += $rustWorker, 'vcruntime140.dll', 'AliasAgent.Desktop.dll',
        'AliasAgent.Desktop.runtimeconfig.json', 'AliasAgent.Desktop.deps.json'
} else {
    $requiredFiles += $manifest.runtime, $manifest.core, 'core/snapshots/dartdev_aot.dart.snapshot'
}
if ($usesRust) { $requiredFiles += $rustHost, 'core/vcruntime140.dll' }
foreach ($required in $requiredFiles) {
    if (!$listed.Contains($required)) { throw "Required release file missing from manifest: $required" }
}
if (!($listed | Where-Object { $_ -like 'web/dist/assets/*.js' })) {
    throw 'The manifest has no Web JavaScript bundle.'
}
foreach ($file in Get-ChildItem -LiteralPath $rootPath -Recurse -Force) {
    $relativePath = $file.FullName.Substring($rootPath.Length + 1).Replace('\', '/')
    if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Linked release entry: $relativePath" }
    if ($file.PSIsContainer) { continue }
    if ($isNative -and $file.Name -match '^(dart(vm|aotruntime)?\.(exe|dll)|.*\.(dart|dill|snapshot|aot))$') {
        throw "Unexpected Dart artifact: $relativePath"
    }
    if ($relativePath -ne 'release-manifest.json' -and !$listed.Contains($relativePath)) {
        throw "Unlisted release file: $relativePath"
    }
}
if ($isNative) {
    $hostHash = (Get-FileHash -LiteralPath (Join-Path $rootPath $rustHost) -Algorithm SHA256).Hash
    if ((Get-FileHash -LiteralPath (Join-Path $rootPath $rustWorker) -Algorithm SHA256).Hash -ne $hostHash) {
        throw 'Native worker and host must be the same executable.'
    }
    $hostBytes = [IO.File]::ReadAllBytes((Join-Path $rootPath $rustHost))
    if ([Text.Encoding]::ASCII.GetString($hostBytes).Contains('TLS fixture requires the isolated test profile')) {
        throw 'Test-only mobile fixture detected in native release.'
    }
    $cliBytes = [IO.File]::ReadAllBytes((Join-Path $rootPath $manifest.cli))
    if (![Text.Encoding]::ASCII.GetString($cliBytes).Contains('aliasagent-native-cli/1')) {
        throw 'Missing native CLI marker: aliasagent.exe'
    }
}
Write-Output "Verified release $($manifest.version), $($listed.Count) files."

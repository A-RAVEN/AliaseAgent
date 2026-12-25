[CmdletBinding(DefaultParameterSetName='Inventory')]
param(
    [Parameter(Mandatory)][string]$ProgramRoot,
    [Parameter(Mandatory,ParameterSetName='AssetSource')][switch]$AssetSource,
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
if ($null -eq $nativeProperty -or $nativeProperty.Value -isnot [bool] -or !$nativeProperty.Value) {
    throw 'Native release must declare nativeRust = true.'
}
$fields = @('version','architecture','shell','cli','transport','nativeRust','worker','host','webRoot','files',
            'reusedManifestSha256','sidecarOverrideSha256')
foreach ($key in $manifest.PSObject.Properties.Name) {
    if ($key -cnotin $fields) { throw "Unexpected field in native manifest: $key" }
}
$decoder = Get-Content -LiteralPath "$PSScriptRoot/windows_decoder.json" -Raw | ConvertFrom-Json
$nativeComponent = '^(?:(?:aliasagent(?:\.desktop|-core|-worker)?|createdump|rg)\.exe|(?:aliasagent\.desktop|webview2loader|sidecar|libcurl|zlib1|msvcp140|vcruntime140(?:_1)?|system(?:\..+)?|microsoft\..+|accessibility|windowsbase|netstandard|clretwrc|clrgc(?:exp)?|clrjit|coreclr|hostfxr|hostpolicy|mscordaccore(?:_amd64_amd64_[\d.]+)?|mscordbi|mscorlib|mscorrc|msquic)\.dll)$'
$requiredEntries = @{
    architecture = 'win-x64'
    shell = 'AliasAgent.Desktop.exe'
    cli = 'aliasagent.exe'
    webRoot = 'web/dist'
    transport = 'rust'
    host = $rustHost
    worker = $rustWorker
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
    if ($relativePath -ceq $decoder.path -and $file.sha256 -ine $decoder.sha256) {
        throw "Unexpected decoder digest: $relativePath"
    }
    if ((Split-Path -Leaf $relativePath) -ieq 'ffmpeg.exe' -and $relativePath -cne $decoder.path) {
        throw "Misplaced decoder: $relativePath"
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

$requiredFiles = @(
    $manifest.shell, $manifest.cli, "$($manifest.webRoot)/index.html", 'WebView2Loader.dll',
    'native/sidecar.dll', 'native/libcurl.dll', 'native/zlib1.dll',
    'native/msvcp140.dll', 'native/vcruntime140.dll', 'native/vcruntime140_1.dll',
    'scripts/browser_worker.py', 'scripts/fetch_worker.py', 'scripts/requirements.txt', 'tools/rg.exe',
    $rustHost, $rustWorker, 'core/vcruntime140.dll', 'vcruntime140.dll', 'AliasAgent.Desktop.dll',
    'AliasAgent.Desktop.runtimeconfig.json', 'AliasAgent.Desktop.deps.json'
)
if (!$AssetSource) { $requiredFiles += $decoder.path }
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
    if (($file.Extension -in '.dll','.exe' -and $file.Name -notmatch $nativeComponent -and $relativePath -cne $decoder.path) -or
        ($relativePath -notlike 'core/rust-licenses/*' -and $file.Extension -notin
         '','.txt','.md','.json','.xml','.html','.js','.css','.svg','.py','.dll','.exe','.png','.woff2','.map')) {
        throw "Unexpected release artifact: $relativePath"
    }
    if ($relativePath -ne 'release-manifest.json' -and !$listed.Contains($relativePath)) {
        throw "Unlisted release file: $relativePath"
    }
}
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
if ($AssetSource) {
    Write-Output "Verified native asset source $($manifest.version) only (not a current package)."
    return
}
Write-Output "Verified release $($manifest.version), $($listed.Count) files."

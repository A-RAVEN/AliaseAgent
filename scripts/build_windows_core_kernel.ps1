[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputFile,
    [string]$DartSdk,
    [string]$EntryPoint = 'bin/alias_agent_core.dart'
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$entry = if ([IO.Path]::IsPathRooted($EntryPoint)) {
    (Resolve-Path -LiteralPath $EntryPoint).Path
} else {
    (Resolve-Path -LiteralPath (Join-Path $repo $EntryPoint)).Path
}
if (!$DartSdk) {
    $flutterBin = Split-Path -Parent (Get-Command flutter.bat).Source
    $DartSdk = Join-Path $flutterBin 'cache/dart-sdk'
}
$kernel = [IO.Path]::GetFullPath($OutputFile)
$dir = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($kernel)).FullName
$name = [guid]::NewGuid().ToString('N')
$manifest = Join-Path $dir "$name.native-assets.json"
$compiled = Join-Path $dir "$name.dill"
try {
    # Match the Windows system SQLite hook in pubspec.yaml when using dartvm directly.
    '{"format-version":[1,0,0],"native-assets":{"windows_x64":{"package:sqlite3/src/ffi/libsqlite3.g.dart":["system","winsqlite3.dll"]}}}' |
        Set-Content -LiteralPath $manifest -Encoding Ascii
    $sdkInternal = Join-Path $DartSdk 'lib/_internal'
    $platform = ([uri](Join-Path $sdkInternal 'vm_platform_strong.dill')).AbsoluteUri
    $argsForCompiler = @(
        (Join-Path $DartSdk 'bin/snapshots/frontend_server_aot.dart.snapshot'),
        '--sdk-root', $sdkInternal, '--platform', $platform, '--target=vm',
        '--packages', (Join-Path $repo '.dart_tool/package_config.json'),
        '--native-assets', $manifest, '--output-dill', $compiled,
        $entry)
    $compilerOutput = & (Join-Path $DartSdk 'bin/dartaotruntime.exe') @argsForCompiler
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $compiled -PathType Leaf)) {
        throw ("Standalone kernel compilation failed:`n" + ($compilerOutput | Select-Object -Last 30 | Out-String))
    }
    Move-Item -LiteralPath $compiled -Destination $kernel -Force
} finally {
    foreach ($file in $manifest, $compiled) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force }
    }
}

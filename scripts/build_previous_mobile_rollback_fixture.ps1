[CmdletBinding()]
param([string]$DartSdk)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$sourceCommit = 'f783056'
if (!$DartSdk) {
    $flutterBin = Split-Path -Parent (Get-Command flutter.bat).Source
    $DartSdk = Join-Path $flutterBin 'cache/dart-sdk'
}
$DartSdk = (Resolve-Path -LiteralPath $DartSdk).Path
$homeOfBuild = Join-Path $repo ('build/previous-mobile-fixture-' + [guid]::NewGuid().ToString('N'))
$source = Join-Path $homeOfBuild 'AliasAgent'
$archive = Join-Path $homeOfBuild 'source.tar'
New-Item -ItemType Directory -Path $source | Out-Null
$commit = & git -C $repo rev-parse "$sourceCommit^{commit}"
if ($LASTEXITCODE -ne 0) { throw 'Cannot identify the pinned 1.1.0 baseline source' }
& git -C $repo archive --format=tar "--output=$archive" $commit
if ($LASTEXITCODE -ne 0) { throw 'Cannot export the pinned source' }
& tar -xf $archive -C $source
if ($LASTEXITCODE -ne 0) { throw 'Cannot extract the pinned source' }
Remove-Item -LiteralPath $archive

# Forward only the two existing MobileGateway test seams through the old runner.
# The version's pairing, cookies, persistence and dispatcher code are untouched.
function Replace-Unique([string]$text, [string]$old, [string]$new) {
    $count = [regex]::Matches($text, [regex]::Escape($old)).Count
    if ($count -ne 1) { throw "Expected one old fixture seam, got $count" }
    return $text.Replace($old, $new)
}
function Edit-FixtureSource([string]$file, [scriptblock]$patch) {
    $file = Join-Path $source $file
    $body = [IO.File]::ReadAllText($file).Replace("`r`n", "`n")
    [IO.File]::WriteAllText($file, (& $patch $body))
}
Edit-FixtureSource 'lib/core/headless_core.dart' {
    param($text)
    $text = Replace-Unique $text "    String? healthRoot,`n  }) async {" @"
    String? healthRoot,
    MobileTunnel Function()? mobileTunnel,
    Future<bool> Function(Uri, String)? verifyMobileEndpoint,
  }) async {
"@
    Replace-Unique $text '        healthRoot: healthRoot,' @"
        healthRoot: healthRoot,
        mobileTunnel: mobileTunnel,
        verifyMobileEndpoint: verifyMobileEndpoint,
"@
}
Edit-FixtureSource 'lib/core/mobile_gateway.dart' {
    param($text)
    $text = Replace-Unique $text 'verifyEndpoint = verify ?? _verify;' 'verifyEndpoint = verify ?? verifyHealth;'
    Replace-Unique $text @"
  static Future<bool> _verify(Uri uri, String nonce) async {
    final client = HttpClient()..connectionTimeout = const Duration(seconds: 6);
"@ @"
  static Future<bool> verifyHealth(Uri uri, String nonce, {
    HttpClient Function()? clientFactory,
  }) async {
    final client = (clientFactory ?? HttpClient.new)()
      ..connectionTimeout = const Duration(seconds: 6);
"@
}
Edit-FixtureSource 'bin/alias_agent_core.dart' {
    param($text)
    $text = Replace-Unique $text "import 'package:alias_agent/core/headless_core.dart';" @"
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
"@
    $text = Replace-Unique $text 'Future<void> main(List<String> args) async {' @"
Future<void> runCoreEntrypoint(List<String> args, {
  required MobileTunnel Function() mobileTunnel,
  required Future<bool> Function(Uri, String) verifyMobileEndpoint,
  DateTime Function()? mobileClock,
}) async {
  if (Platform.environment['ALIASAGENT_PROFILE'] != 'test') {
    stderr.writeln('Previous rollback fixture requires test profile');
    exitCode = 2;
    return;
  }
"@
    $text = Replace-Unique $text 'await _serve(options, configPath, lockPath, webRoot, runtime);' @"
await _serve(options, configPath, lockPath, webRoot, runtime,
        mobileTunnel, verifyMobileEndpoint);
"@
    $text = Replace-Unique $text 'String? webRoot, RuntimePaths runtime) async {' @"
String? webRoot, RuntimePaths runtime, MobileTunnel Function() mobileTunnel,
    Future<bool> Function(Uri, String) verifyMobileEndpoint) async {
"@
    Replace-Unique $text '      enforceDataLock: true,' @"
      enforceDataLock: true,
      mobileTunnel: mobileTunnel,
      verifyMobileEndpoint: verifyMobileEndpoint,
"@
}
$fixture = 'test/fixtures/mobile_transport_worker.dart'
New-Item -ItemType Directory -Path (Join-Path $source 'test/fixtures') -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $repo $fixture) -Destination (Join-Path $source $fixture)
$builder = 'scripts/build_windows_core_kernel.ps1'
Copy-Item -LiteralPath (Join-Path $repo $builder) -Destination (Join-Path $source $builder) -Force
$kernel = Join-Path $homeOfBuild 'previous-source-fixture.dill'
Push-Location $source
try {
    & (Join-Path $DartSdk 'bin/dart.exe') pub get --offline
    if ($LASTEXITCODE -ne 0) { throw 'Offline baseline dependencies are unavailable' }
    & (Join-Path $source $builder) -DartSdk $DartSdk -EntryPoint $fixture -OutputFile $kernel
} finally {
    Pop-Location
}
[ordered]@{
    revision = $commit
    scope = '1.1.0 source fixture, not the published kernel'
    kernel = $kernel
    kernelSha256 = (Get-FileHash -LiteralPath $kernel).Hash
    credentialSourceSha256 = (Get-FileHash -LiteralPath (Join-Path $source 'lib/core/mobile_credentials.dart')).Hash
} | ConvertTo-Json | Tee-Object -FilePath (Join-Path $homeOfBuild 'build-result.json')

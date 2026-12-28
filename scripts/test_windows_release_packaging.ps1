[CmdletBinding()]
param(
    [string]$ProgramRoot
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
$packager = Join-Path $PSScriptRoot 'package_windows_release_zip.ps1'
$workflowPath = Join-Path $repo '.github\workflows\windows-release.yml'

function Assert-True([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw "ASSERT FAILED: $Message" }
}

function Invoke-PackagerSubprocess([string[]]$ScriptArgs) {
    $shellExe = if ($PSVersionTable.PSVersion.Major -ge 6) { (Get-Command pwsh.exe).Source } else { (Get-Command powershell.exe).Source }
    $psi = New-Object Diagnostics.ProcessStartInfo $shellExe
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.WorkingDirectory = $repo
    $allArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $packager) + $ScriptArgs
    if ($PSVersionTable.PSVersion.Major -ge 6) {
        foreach ($a in $allArgs) { $psi.ArgumentList.Add($a) }
    } else {
        $escaped = foreach ($v in $allArgs) {
            if ($v -match '[\s"]') { '"' + ($v -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $v }
        }
        $psi.Arguments = ($escaped -join ' ')
    }
    $proc = [Diagnostics.Process]::Start($psi)
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    $proc.WaitForExit()
    return [pscustomobject]@{
        ExitCode = $proc.ExitCode
        StdOut = $stdoutTask.Result
        StdErr = $stderrTask.Result
    }
}

function Get-DirectoryFingerprint([string]$Path) {
    $root = (Get-Item -LiteralPath $Path).FullName.TrimEnd('\')
    $entries = Get-ChildItem -LiteralPath $root -Recurse -Force | Sort-Object FullName | ForEach-Object {
        $rel = $_.FullName.Substring($root.Length + 1).Replace('\', '/')
        if ($_.PSIsContainer) {
            "D|$rel"
        } else {
            "F|$rel|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)"
        }
    }
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes(($entries -join "`n"))
        return ([BitConverter]::ToString($sha.ComputeHash($bytes)) -replace '-', '').ToLowerInvariant()
    } finally { $sha.Dispose() }
}

function Resolve-InstalledReleaseRoot([string]$Explicit) {
    if ($Explicit) {
        Assert-True (Test-Path -LiteralPath $Explicit -PathType Container) "Specified -ProgramRoot does not exist: $Explicit"
        return (Get-Item -LiteralPath $Explicit).FullName
    }
    $programsDir = Join-Path $env:LOCALAPPDATA 'Programs\AliasAgent'
    Assert-True (Test-Path -LiteralPath $programsDir -PathType Container) "No installed release directory found under $programsDir; pass -ProgramRoot explicitly."
    $candidates = @(Get-ChildItem -LiteralPath $programsDir -Directory -Filter 'AliasAgent-*-win-x64' | Where-Object {
        Test-Path -LiteralPath (Join-Path $_.FullName 'release-manifest.json') -PathType Leaf
    } | Sort-Object Name -Descending)
    Assert-True ($candidates.Count -gt 0) "No AliasAgent-*-win-x64 release found under $programsDir"
    return $candidates[0].FullName
}

# 1. Static YAML contract verification
Assert-True (Test-Path -LiteralPath $workflowPath -PathType Leaf) "Missing workflow file: $workflowPath"
$yaml = [IO.File]::ReadAllText($workflowPath, [Text.Encoding]::UTF8)
$yamlLines = $yaml -split "`r?`n"

# Trigger must be workflow_dispatch only (no push / pull_request / schedule / release triggers)
$onIdx = -1
for ($i = 0; $i -lt $yamlLines.Length; $i++) {
    if ($yamlLines[$i] -match '^on:\s*$') { $onIdx = $i; break }
}
Assert-True ($onIdx -ge 0) 'Workflow must declare an on: block.'
$onLines = New-Object System.Collections.Generic.List[string]
for ($i = $onIdx + 1; $i -lt $yamlLines.Length; $i++) {
    $line = $yamlLines[$i]
    if ($line -match '^\S') { break }
    $onLines.Add($line)
}
$onBody = ($onLines -join "`n")
Assert-True ($onBody -match '(?m)^[ \t]+workflow_dispatch:') 'Workflow must trigger on workflow_dispatch.'
foreach ($forbiddenTrigger in @('push:', 'pull_request:', 'pull_request_target:', 'schedule:', 'release:')) {
    Assert-True ($onBody -notmatch ("(?m)^[ \t]+" + [regex]::Escape($forbiddenTrigger))) "Workflow must not declare trigger $forbiddenTrigger"
}

# Permissions, draft default, pwsh default shell
Assert-True ($yaml -match '(?m)^permissions:\s*\r?\n[ \t]+contents:\s*write\b') 'Workflow must restrict permissions to contents: write.'
$draftIdx = -1
for ($i = 0; $i -lt $yamlLines.Length; $i++) {
    if ($yamlLines[$i] -match '^[ \t]+draft:\s*$') { $draftIdx = $i; break }
}
Assert-True ($draftIdx -ge 0) 'Workflow must declare draft input.'
$draftIndent = ($yamlLines[$draftIdx] -replace '^([ \t]*).*$', '$1').Length
$draftDefaultTrue = $false
for ($i = $draftIdx + 1; $i -lt $yamlLines.Length; $i++) {
    $line = $yamlLines[$i]
    if ($line.Trim().Length -eq 0) { continue }
    $ind = ($line -replace '^([ \t]*).*$', '$1').Length
    if ($ind -le $draftIndent) { break }
    if ($line -match '^[ \t]+default:\s*true\s*$') { $draftDefaultTrue = $true; break }
}
Assert-True $draftDefaultTrue 'Workflow input draft must default to true.'
Assert-True ($yaml -match '(?m)^defaults:\s*\r?\n[ \t]+run:\s*\r?\n[ \t]+shell:\s*pwsh\b') 'Workflow must set defaults.run.shell: pwsh.'

# No direct ${{ inputs.* }} or ${{ github.event.inputs.* }} interpolation inside any run: block
$runCount = 0
for ($i = 0; $i -lt $yamlLines.Length; $i++) {
    $line = $yamlLines[$i]
    if ($line -match '^([ \t]+)run:\s*(.*)$') {
        $runCount++
        $baseIndent = $Matches[1].Length
        $rest = $Matches[2].Trim()
        if ($rest -match '^[|>][-+]?$') {
            for ($j = $i + 1; $j -lt $yamlLines.Length; $j++) {
                $sub = $yamlLines[$j]
                if ($sub.Trim().Length -eq 0) { continue }
                $subIndent = ($sub -replace '^([ \t]*).*$', '$1').Length
                if ($subIndent -le $baseIndent) { break }
                Assert-True ($sub -notmatch '\$\{\{\s*(?:github\.event\.)?inputs\.') "Direct inputs interpolation found inside run: block (line $($j + 1)): $sub"
            }
        } else {
            Assert-True ($rest -notmatch '\$\{\{\s*(?:github\.event\.)?inputs\.') "Direct inputs interpolation found inside inline run: (line $($i + 1)): $rest"
        }
    }
}
Assert-True ($runCount -gt 0) 'Workflow must contain run: steps.'

# Required prerequisites & pipeline steps
$requiredSnippets = @(
    'global-json-file:\s*global\.json',
    'web/package-lock\.json',
    'rust/Cargo\.lock',
    'VCPKG_ROOT',
    'curl\[schannel\]:x64-windows',
    'zlib:x64-windows',
    'tools/rg\.exe',
    'd0f534024c42afd6cb4d38907c25cd2b249b79bbe6cc1dbee8e3e37c2b6e25a1',
    'scripts/build_windows_release\.ps1',
    '-CargoTargetDirectory',
    'Start-Process\b[^\r\n]*--selftest[^\r\n]*-Wait',
    'aliasagent\.exe',
    '--help',
    'scripts/package_windows_release_zip\.ps1',
    '-VerifyRoundTrip',
    'gh\b[^\r\n]*@ghArguments|gh\s+release\s+create',
    '--draft',
    'GH_TOKEN:\s*\$\{\{\s*secrets\.GITHUB_TOKEN\s*\}\}'
)
foreach ($pattern in $requiredSnippets) {
    Assert-True ($yaml -match $pattern) "Workflow missing required contract pattern: $pattern"
}
Write-Output '[PASS] YAML workflow contract checks (workflow_dispatch only, draft=true, pwsh, zero run: input interpolation, full prerequisites & pipeline)'

# 2. Resolve real read-only source release directory
$sourceRoot = Resolve-InstalledReleaseRoot $ProgramRoot
$sourceManifest = Get-Content -LiteralPath (Join-Path $sourceRoot 'release-manifest.json') -Raw | ConvertFrom-Json
$version = [string]$sourceManifest.version
$dirName = "AliasAgent-$version-win-x64"
$expectedFileCount = @($sourceManifest.files).Count
$expectedManifestHash = (Get-FileHash -LiteralPath (Join-Path $sourceRoot 'release-manifest.json') -Algorithm SHA256).Hash.ToLowerInvariant()
$expectedCliHash = (Get-FileHash -LiteralPath (Join-Path $sourceRoot 'aliasagent.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
$fingerprintBefore = Get-DirectoryFingerprint $sourceRoot
Write-Output "[INFO] Read-only source release: $sourceRoot (version=$version, files=$expectedFileCount)"

$tempParent = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName.TrimEnd('\')
$workLeaf = 'aliasagent-pkg-test-' + [guid]::NewGuid().ToString('N')
$workRoot = (New-Item -ItemType Directory -Path (Join-Path $tempParent $workLeaf) -Force).FullName

try {
    # 3. Negative case A: output directory inside source directory must be rejected
    $nestedOut = Join-Path $sourceRoot 'nested-output-should-fail'
    $resNested = Invoke-PackagerSubprocess @('-ProgramRoot', $sourceRoot, '-OutputDirectory', $nestedOut)
    Assert-True ($resNested.ExitCode -ne 0) 'Nested -OutputDirectory inside -ProgramRoot must fail.'
    Assert-True (!(Test-Path -LiteralPath $nestedOut)) 'Nested -OutputDirectory must not be created.'
    Write-Output '[PASS] Negative case A: nested -OutputDirectory inside -ProgramRoot rejected'

    # 4. Negative case B: damaged release copy must be rejected with zero leftover files
    $corruptRoot = Join-Path $workRoot $dirName
    $corruptOut = Join-Path $workRoot 'corrupt-out'
    New-Item -ItemType Directory -Path $corruptRoot -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $sourceRoot 'release-manifest.json') -Destination (Join-Path $corruptRoot 'release-manifest.json')
    Copy-Item -LiteralPath (Join-Path $sourceRoot 'aliasagent.exe') -Destination (Join-Path $corruptRoot 'aliasagent.exe')
    $resCorrupt = Invoke-PackagerSubprocess @('-ProgramRoot', $corruptRoot, '-OutputDirectory', $corruptOut)
    Assert-True ($resCorrupt.ExitCode -ne 0) 'Damaged release copy must fail manifest gate.'
    if (Test-Path -LiteralPath $corruptOut) {
        Assert-True (@(Get-ChildItem -LiteralPath $corruptOut -Force).Count -eq 0) 'Damaged release copy must leave zero artifacts in output directory.'
    }
    Write-Output '[PASS] Negative case B: damaged release copy rejected with zero leftover artifacts'

    # 5. Positive case: package real read-only release with -VerifyRoundTrip
    $posOut = Join-Path $workRoot 'positive-out'
    $resPos = Invoke-PackagerSubprocess @('-ProgramRoot', $sourceRoot, '-OutputDirectory', $posOut, '-VerifyRoundTrip')
    Assert-True ($resPos.ExitCode -eq 0) "Positive packaging failed (exit=$($resPos.ExitCode)): $($resPos.StdErr)"
    $summary = $resPos.StdOut | ConvertFrom-Json

    $zipPath = Join-Path $posOut "$dirName.zip"
    $shaPath = Join-Path $posOut "$dirName.zip.sha256"
    $hashesPath = Join-Path $posOut "$dirName-hashes.json"
    foreach ($artifact in @($zipPath, $shaPath, $hashesPath)) {
        Assert-True (Test-Path -LiteralPath $artifact -PathType Leaf) "Missing expected artifact: $artifact"
    }

    # Verify UTF-8 no-BOM and LF-only for .sha256 and -hashes.json
    foreach ($textArtifact in @($shaPath, $hashesPath)) {
        $rawBytes = [IO.File]::ReadAllBytes($textArtifact)
        $hasBom = ($rawBytes.Length -ge 3 -and $rawBytes[0] -eq 0xEF -and $rawBytes[1] -eq 0xBB -and $rawBytes[2] -eq 0xBF)
        Assert-True (!$hasBom) "Artifact must not contain UTF-8 BOM: $textArtifact"
        Assert-True (!($rawBytes -contains 0x0D)) "Artifact must use LF without CR: $textArtifact"
    }

    $actualZipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $shaContent = [IO.File]::ReadAllText($shaPath, [Text.UTF8Encoding]::new($false))
    Assert-True ($shaContent -ceq "$actualZipHash  $dirName.zip`n") "Unexpected .sha256 content: $shaContent"

    $hashesDoc = [IO.File]::ReadAllText($hashesPath, [Text.UTF8Encoding]::new($false)) | ConvertFrom-Json
    Assert-True ($hashesDoc.version -ceq $version) 'hashes.json version mismatch'
    Assert-True ($hashesDoc.directoryName -ceq $dirName) 'hashes.json directoryName mismatch'
    Assert-True ($hashesDoc.zipFile -ceq "$dirName.zip") 'hashes.json zipFile mismatch'
    Assert-True ($hashesDoc.zipSha256 -ceq $actualZipHash) 'hashes.json zipSha256 mismatch'
    Assert-True ($hashesDoc.manifestSha256 -ceq $expectedManifestHash) 'hashes.json manifestSha256 mismatch'
    Assert-True ($hashesDoc.cliSha256 -ceq $expectedCliHash) 'hashes.json cliSha256 mismatch'
    Assert-True ([int]$hashesDoc.fileCount -eq $expectedFileCount) 'hashes.json fileCount mismatch'
    Assert-True ($summary.zipSha256 -ceq $actualZipHash -and $summary.verifyRoundTrip -eq $true) 'JSON summary mismatch'

    # Verify ZIP entries: forward slashes only, top-level dirName/, exact manifest files + release-manifest.json
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        Assert-True ($zip.Entries.Count -eq ($expectedFileCount + 1)) "Expected $($expectedFileCount + 1) ZIP entries, got $($zip.Entries.Count)"
        $entryNames = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        foreach ($entry in $zip.Entries) {
            Assert-True (!$entry.FullName.Contains('\')) "ZIP entry contains backslash: $($entry.FullName)"
            Assert-True ($entry.FullName.StartsWith("$dirName/", [StringComparison]::Ordinal)) "ZIP entry missing top-level dir: $($entry.FullName)"
            Assert-True ($entryNames.Add($entry.FullName)) "Duplicate ZIP entry: $($entry.FullName)"
        }
        Assert-True ($entryNames.Contains("$dirName/release-manifest.json")) 'ZIP missing release-manifest.json'
        Assert-True ($entryNames.Contains("$dirName/aliasagent.exe")) 'ZIP missing aliasagent.exe'
    } finally { $zip.Dispose() }
    Write-Output "[PASS] Positive case: ZIP + UTF-8 no-BOM .sha256 + -hashes.json + forward-slash entries ($($expectedFileCount + 1)) + round-trip verification passed"

    # 6. Negative case C: re-running without -Force must refuse overwrite and keep existing files intact
    $sentinel = "sentinel-keep`n"
    [IO.File]::WriteAllText($shaPath, $sentinel, [Text.UTF8Encoding]::new($false))
    $resNoForce = Invoke-PackagerSubprocess @('-ProgramRoot', $sourceRoot, '-OutputDirectory', $posOut)
    Assert-True ($resNoForce.ExitCode -ne 0) 'Re-running without -Force must fail when output files already exist.'
    Assert-True (([IO.File]::ReadAllText($shaPath, [Text.UTF8Encoding]::new($false))) -ceq $sentinel) 'Refused overwrite must not mutate existing artifact.'
    Write-Output '[PASS] Negative case C: overwrite without -Force refused without mutating existing artifacts'

    # 7. Verify read-only source release directory was completely untouched
    $fingerprintAfter = Get-DirectoryFingerprint $sourceRoot
    Assert-True ($fingerprintBefore -ceq $fingerprintAfter) 'Source release directory fingerprint changed during packaging test!'
    Write-Output "[PASS] Source release directory remained strictly untouched (fingerprint=$fingerprintAfter)"
} finally {
    $workItem = Get-Item -LiteralPath $workRoot -Force -ErrorAction SilentlyContinue
    if ($workItem -and $workItem.Parent.FullName -eq $tempParent -and $workItem.Name -eq $workLeaf -and
        !($workItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $workItem.FullName -Recurse -Force
    }
}

Assert-True (!(Test-Path -LiteralPath $workRoot)) "Temporary work directory was not cleaned up: $workRoot"
Write-Output '[PASS] All Windows release packaging & GitHub Actions workflow contract checks succeeded.'

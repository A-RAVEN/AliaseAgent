# Exercise omissions and substitutions on a private copy. Never run the binaries.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$ProgramRoot)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$check = Join-Path $PSScriptRoot 'test_windows_release.ps1'
$source = (Get-Item -LiteralPath $ProgramRoot).FullName
$original = Join-Path $source 'release-manifest.json'
$manifest = Get-Content -LiteralPath $original -Raw | ConvertFrom-Json
if ($manifest.nativeRust -ne $true) { throw 'A native candidate is required.' }
$parent = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName.TrimEnd('\')
$leaf = 'aliasagent-inventory-' + [guid]::NewGuid().ToString('N')
$root = (New-Item -Path (Join-Path $parent $leaf) -ItemType Directory).FullName
$copy = Join-Path $root 'release-manifest.json'
$results = [Collections.Generic.List[object]]::new()
function Confirm-InventoryFailure([string]$Scenario,[string]$Expected) {
    try { & $check -ProgramRoot $root | Out-Null }
    catch {
        if ($_.Exception.Message -cne $Expected) { throw }
        $results.Add([ordered]@{case=$Scenario;error=$Expected})
        return
    }
    throw "Corrupt package accepted: $Scenario"
}
try {
    # Copy only ordinary entries in the verified source tree.
    & $check -ProgramRoot $source | Out-Null
    Get-ChildItem -LiteralPath $source -Force | Copy-Item -Destination $root -Recurse -Force
    foreach ($property in @('nativeRust', 'transport')) {
        $sample = Get-Content -LiteralPath $original -Raw | ConvertFrom-Json
        $sample.PSObject.Properties.Remove($property)
        $sample | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $copy -Encoding utf8
        $reason = if ($property -eq 'nativeRust') { 'Native release must declare nativeRust = true.' }
            else { 'Expected release manifest entry transport = rust.' }
        Confirm-InventoryFailure "missing $property" $reason
    }
    $sample = Get-Content -LiteralPath $original -Raw | ConvertFrom-Json
    $sample | Add-Member -MemberType NoteProperty -Name runtime -Value 'retired'
    $sample | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $copy -Encoding utf8
    Confirm-InventoryFailure 'retired runtime' 'Unexpected field in native manifest: runtime'
    Copy-Item -LiteralPath $original -Destination $copy -Force
    foreach ($item in @('core/aliasagent-core.exe','core/aliasagent-worker.exe','aliasagent.exe','native/sidecar.dll','web/dist/index.html')) {
        $file = Join-Path $root $item
        Remove-Item -LiteralPath $file -Force
        Confirm-InventoryFailure "missing $item" "Missing release file: $item"
        Copy-Item -LiteralPath (Join-Path $source $item) -Destination $file
    }
    $item = 'AliasAgent.Desktop.runtimeconfig.json'
    $manifest.files = @($manifest.files | Where-Object path -ne $item)
    ConvertTo-Json -InputObject $manifest -Depth 8 | Set-Content -LiteralPath $copy -Encoding utf8
    Confirm-InventoryFailure 'incomplete shell manifest' "Required release file missing from manifest: $item"
    Copy-Item -LiteralPath $original -Destination $copy -Force
    $extra = Join-Path $root 'core/extra.dill'
    [IO.File]::WriteAllText($extra,'test')
    Confirm-InventoryFailure 'legacy kernel' 'Unexpected release artifact: core/extra.dill'
    Remove-Item -LiteralPath $extra
    $engine = Join-Path $root 'core/unexpected.exe'
    [IO.File]::WriteAllText($engine, 'test')
    $sample = Get-Content -LiteralPath $original -Raw | ConvertFrom-Json
    $sample.files += @{path='core/unexpected.exe';sha256=(Get-FileHash -LiteralPath $engine).Hash}
    $sample | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $copy -Encoding utf8
    Confirm-InventoryFailure 'listed unknown engine' 'Unexpected release artifact: core/unexpected.exe'
    Remove-Item -LiteralPath $engine
    Copy-Item -LiteralPath $original -Destination $copy -Force
    [IO.File]::AppendAllText((Join-Path $root 'core/aliasagent-core.exe'),'invalid')
    Confirm-InventoryFailure 'changed host' 'Mismatched release file: core/aliasagent-core.exe'
} finally {
    $actual = Get-Item -LiteralPath $root -Force
    if ($actual.Parent.FullName -ne $parent -or $actual.Name -ne $leaf -or
        ($actual.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected scratch directory'
    }
    Remove-Item -LiteralPath $actual.FullName -Force -Recurse
}
[ordered]@{version=$manifest.version; manifestSha256=(Get-FileHash -LiteralPath $original).Hash;
    cases=$results; cleaned=!(Test-Path -LiteralPath $root)} | ConvertTo-Json -Depth 5

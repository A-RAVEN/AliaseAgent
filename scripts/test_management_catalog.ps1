#requires -Version 7.3
[CmdletBinding()]
param([Parameter(Mandatory)][string[]]$Names, [switch]$MobileFixture)
$ErrorActionPreference = 'Stop'
$fixtures = Join-Path $PSScriptRoot '../rust/core-host/tests/fixtures'
$expected = [Collections.Generic.List[string]]::new()
$expected.AddRange([string[]](Get-Content "$fixtures/public_methods_v1.txt"))
$base = $expected.Count
foreach ($row in (Get-Content "$fixtures/public_extensions_v1.json" -Raw | ConvertFrom-Json)) {
    $index = $expected.IndexOf($row.anchor)
    if ($index -lt 0) { throw "Unknown extension anchor $($row.anchor)" }
    $expected.InsertRange(($index + [int]$row.after), [string[]]$row.methods)
}
if ($MobileFixture) { $expected.Add('workspace.paired') }
foreach ($list in @($expected, $Names)) {
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($name in $list) {
        if (!$seen.Add($name)) { throw "Duplicate method $name" }
    }
}
for ($i=0; $i -lt [Math]::Max($expected.Count, $Names.Count); $i++) {
    if ($i -ge $expected.Count) { throw "Unapproved method $($Names[$i])" }
    if ($i -ge $Names.Count) { throw "Missing method $($expected[$i])" }
    if ($expected[$i] -cne $Names[$i]) {
        throw "Public method #$i expected $($expected[$i]), got $($Names[$i])"
    }
}
Write-Output "CLI catalog matches v1 ($base) and approved additions ($($Names.Count - $base)). Fixture=$MobileFixture"

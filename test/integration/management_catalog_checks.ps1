#requires -Version 7.3
# Offline contract regression. The input is the actual CLI result, never the expectation.
param([Parameter(Mandatory)][string[]]$Names)
$ErrorActionPreference = 'Stop'
$check = Join-Path $PSScriptRoot '../../scripts/test_management_catalog.ps1'
& $check -Names $Names
& $check -Names ($Names + 'workspace.paired') -MobileFixture
function Assert-Rejected($Values, $Pattern) {
    try { & $check -Names $Values }
    catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        Write-Output $_.Exception.Message
        return
    }
    throw "Incorrectly accepted $Pattern"
}
$changed = $Names.Clone()
$changed[0] = 'unapproved.replace'
Assert-Rejected $changed 'unapproved.replace'
Assert-Rejected ($Names + $Names[0]) 'Duplicate'
Assert-Rejected ($Names[0..($Names.Count-2)]) 'Missing'
Assert-Rejected ($Names + 'unapproved.add') 'Unapproved'
Assert-Rejected ($Names + 'workspace.paired') 'Unapproved'

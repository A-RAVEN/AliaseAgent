param(
    [Parameter(Mandatory)][ValidateSet('dev', 'daily', 'test')][string]$Profile,
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][string]$Provider,
    [string]$Model = '',
    [int]$Port
)

$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$cli = Join-Path $PSScriptRoot '../aliasagent.cmd'
$flags = @('--profile', $Profile)
if ($Port) { $flags += @('--port', $Port) }

function Invoke-AliasCall($Method, $Params) {
    $output = ConvertTo-Json -InputObject $Params -Depth 8 -Compress |
        & $cli @flags call $Method
    if ($LASTEXITCODE -ne 0) { throw "$Method exited with $LASTEXITCODE" }
    return ($output | ConvertFrom-Json)
}

$catalog = Invoke-AliasCall 'template.list' @{ includeLocalCodex = $true }
$target = $catalog.executionTargets | Where-Object { $_.provider -ceq $Provider }
if (!$target) { throw "Execution target unavailable: $Provider" }
if ($target.modelRequired -and !$Model) { throw '-Model is required for this execution target' }
$group = $catalog.toolGroups | Where-Object { $_.id -ceq 'file-read' }
if (!$group) { throw 'The current catalog has no file-read group' }
$names = @($group.tools.name | Where-Object { $_ -cne 'read_image' })
if ($names.Count -eq 0) { throw 'The current file-read group has no tools after filtering' }

$request = @{
    name = $Name
    provider = $Provider
    model = $Model
    tools = $names
    systemPrompt = 'Locate and read the requested text files, then summarize the findings.'
}
Invoke-AliasCall 'template.save' $request | Out-Null
$saved = (Invoke-AliasCall 'template.list' @{}).templates |
    Where-Object { $_.name -ceq $Name }
if (!$saved -or @($saved.tools).Count -ne $names.Count -or
    (Compare-Object $names @($saved.tools) -CaseSensitive)) {
    throw 'Saved template tools differ from the requested tools'
}
$saved | ConvertTo-Json -Depth 8

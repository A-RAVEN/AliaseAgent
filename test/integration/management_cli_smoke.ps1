# Uses two disposable data roots and a fixture gateway that is never contacted.
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$cli = Join-Path $repo 'scripts/aliasagent.cmd'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ('alias-cli-' + [Guid]::NewGuid())
$savedEnvironment = @{}
foreach ($key in 'ALIASAGENT_PROFILE', 'ALIASAGENT_DATA_ROOT', 'ALIASAGENT_PROGRAM_ROOT') {
    $savedEnvironment[$key] = [Environment]::GetEnvironmentVariable($key)
}
$cores = @()

function Assert-That($Condition, $Message) {
    if (-not $Condition) { throw $Message }
}

function Select-Core($Core) {
    $env:ALIASAGENT_PROFILE = $Core.Profile
    $env:ALIASAGENT_DATA_ROOT = $Core.Root
}

function Invoke-Call($Core, $Method, $Params, $Expected = 0, $Port = $null) {
    Select-Core $Core
    $flags = @('--profile', $Core.Profile)
    if ($null -ne $Port) { $flags += @('--port', $Port) }
    $errorFile = Join-Path $fixture 'cli-error.txt'
    $value = ConvertTo-Json -InputObject $Params -Depth 8 -Compress |
        & $cli @flags call $Method 2>$errorFile
    Assert-That ($LASTEXITCODE -eq $Expected) "Unexpected exit $LASTEXITCODE for $Method. $(Get-Content $errorFile -Raw)"
    if ($Expected -ne 0) {
        Assert-That (-not $value) "Unexpected stdout for failed method $Method"
        return (Get-Content $errorFile -Raw | ConvertFrom-Json)
    }
    return ($value | ConvertFrom-Json)
}

try {
    $env:ALIASAGENT_PROGRAM_ROOT = $null
    foreach ($profile in 'dev', 'test') {
        $root = Join-Path $fixture $profile
        [IO.Directory]::CreateDirectory($root) | Out-Null
        $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
        $listener.Start()
        $port = $listener.LocalEndpoint.Port
        $listener.Stop()
        $settings = @{
            core = @{ port = $port }
            providers = @{ fixture = @{ base_url = 'http://127.0.0.1:1'; api_key = 'fixture' } }
            agent_types = @{}
        } | ConvertTo-Json -Depth 6
        [IO.File]::WriteAllText((Join-Path $root 'config.json'), $settings)
        $core = @{ Profile = $profile; Root = $root; Port = $port }
        Select-Core $core
        $core.Process = Start-Process -FilePath $env:ComSpec -ArgumentList '/d /c dart run bin/alias_agent_core.dart' -WorkingDirectory $repo -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $root 'out.txt') -RedirectStandardError (Join-Path $root 'err.txt')
        $cores += $core
    }
    $dev, $test = $cores
    foreach ($core in $cores) {
        $deadline = [DateTime]::UtcNow.AddSeconds(100)
        $outputFile = Join-Path $core.Root 'out.txt'
        while ((Get-Content -LiteralPath $outputFile -Raw) -notmatch "URL:\s+http://127\.0\.0\.1:$($core.Port)") {
            if ($core.Process.HasExited -or [DateTime]::UtcNow -gt $deadline) {
                throw "Core failed to start. $(Get-Content $outputFile -Raw) $(Get-Content (Join-Path $core.Root 'err.txt') -Raw)"
            }
            Start-Sleep -Milliseconds 200
        }
    }
    $help = & $cli --profile daily methods template.save | ConvertFrom-Json
    Assert-That ($help.method -eq 'template.save') 'Offline help should work'
    $names = ConvertFrom-Json -InputObject (& $cli --profile daily methods)
    Assert-That ($names -contains 'imageGeneration.setDefault') 'Image settings must be listed'
    $imageHelp = & $cli --profile daily methods imageGeneration.setDefault | ConvertFrom-Json
    Assert-That ($imageHelp.required -contains 'target') 'Image default requires target'
    Assert-That ($imageHelp.paramsExample.target.source -eq 'catalog') 'Default help example must identify its source'
    foreach ($method in @('template.save','template.patch','template.derive')) {
        $templateHelp = & $cli --profile daily methods $method | ConvertFrom-Json
        Assert-That ($templateHelp.notes.Contains('imageGenerationModel')) "$method must document per-template image model selection"
    }
    $registration = (Get-Content (Join-Path $dev.Root 'out.txt') | Select-String '^\s+RPC:\s+(.*)$').Matches[0].Groups[1].Value
    Assert-That (($names -join ', ') -ceq $registration) 'Discovery differs from live registration'

    $name = -join ([char[]](0x5BA1, 0x7A3F, 0x5458))
    $prompt = "$name `"sample.md`"`n$name"
    $params = @{ name = $name; provider = 'fixture'; model = 'model'; systemPrompt = $prompt; tools = @('read_file') }
    Assert-That ((Invoke-Call $dev 'template.save' $params 3 $test.Port).kind -eq 'connection') 'Expected wrong-profile rejection'
    Assert-That ((Invoke-Call $test 'template.save' $params 3 $dev.Port).kind -eq 'connection') 'Expected wrong-port rejection'
    Assert-That ($name -cnotin (Invoke-Call $test 'template.list' @{}).templates.name) 'Wrong instance was modified'
    $created = Invoke-Call $dev 'template.save' $params
    Assert-That ($created.template.system_prompt -ceq $prompt) 'Prompt differs in save response'
    $saved = (Invoke-Call $dev 'template.list' @{}).templates | Where-Object { $_.name -ceq $name }
    Assert-That ($saved.system_prompt -ceq $prompt) 'Prompt differs when read back from disk'
    Select-Core $test
    $example = Join-Path $repo 'scripts/agent_management/create_file_reader.ps1'
    $fileReader = & $example -Profile test -Port $test.Port -Name 'file-reader-fixture' -Provider 'fixture' -Model 'model' |
        ConvertFrom-Json
    $group = (Invoke-Call $test 'template.list' @{} 0 $test.Port).toolGroups |
        Where-Object id -ceq 'file-read'
    $expectedNames = @($group.tools.name | Where-Object { $_ -cne 'read_image' })
    Assert-That ($expectedNames.Count -gt 0 -and 'read_file' -cin $fileReader.tools -and
        'read_image' -cnotin $fileReader.tools -and
        !(Compare-Object $expectedNames @($fileReader.tools) -CaseSensitive)) 'File reader tools differ from the live group'
    Assert-That ((Invoke-Call $dev 'template.save' $params 4).kind -eq 'rpc') 'Expected duplicate-name RPC error'
    $inputError = Join-Path $fixture 'input-error.txt'
    $value = '[]' | & $cli call template.save 2>$inputError
    Assert-That ($LASTEXITCODE -eq 2 -and -not $value) 'Expected input error for non-object JSON'
    Assert-That ((Get-Content $inputError -Raw | ConvertFrom-Json).kind -eq 'input') 'Missing input error kind'

    & dart test/integration/management_task_cli_fixture.dart $cli
    Assert-That ($LASTEXITCODE -eq 0) 'Task query/wait wire scenarios failed'

    foreach ($core in $cores) {
        Invoke-Call $core 'core.shutdown' @{} | Out-Null
        Assert-That ($core.Process.WaitForExit(10000)) 'Core did not stop'
    }
    Assert-That ((Invoke-Call $dev 'core.ping' @{} 3).kind -eq 'connection') 'Expected stopped-core connection error'
    Write-Output 'Management CLI smoke passed.'
} finally {
    foreach ($core in $cores) {
        if (!$core.Process.HasExited) { & taskkill.exe /PID $core.Process.Id /T /F | Out-Null }
    }
    foreach ($key in $savedEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($key, $savedEnvironment[$key])
    }
    $root = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $target = [IO.Path]::GetFullPath($fixture)
    if ($target.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) -and
        (Split-Path $target -Leaf) -like 'alias-cli-*' -and (Test-Path -LiteralPath $target)) {
        Remove-Item -LiteralPath $target -Recurse -Force
    }
}

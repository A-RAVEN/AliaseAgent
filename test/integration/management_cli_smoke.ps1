#requires -Version 7.3
param([switch]$FixtureOnly)
if (!$FixtureOnly) { throw 'Historical protocol fixture only. This is not dev product acceptance.' }
Write-Warning 'source=isolated-core productAcceptance=false'
# One isolated native core. Negative checks target that instance or an unbound port.
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$cli = Join-Path $repo 'scripts/aliasagent.cmd'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ('alias-cli-' + [Guid]::NewGuid())
$savedEnvironment = @{}
foreach ($key in 'ALIASAGENT_PROFILE', 'ALIASAGENT_DATA_ROOT', 'ALIASAGENT_PROGRAM_ROOT') {
    $savedEnvironment[$key] = [Environment]::GetEnvironmentVariable($key)
}
if (Get-Process -Name 'AliasAgent.Desktop','aliasagent-core','aliasagent-worker','emulator','qemu-system-x86_64' -ErrorAction SilentlyContinue) { throw 'Acceptance slot occupied' }
$process = $null
$passed = $false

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
    $env:ALIASAGENT_PROGRAM_ROOT = $repo
    $profile = 'test'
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
    $exe = (Resolve-Path "$repo/rust/core-host/target/debug/aliasagent-core.exe").Path
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.WorkingDirectory = $repo
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $info.RedirectStandardError = $true
    $info.Environment['ALIASAGENT_LAUNCH_ID'] = [guid]::NewGuid().ToString('N')
    foreach ($v in @('--worker',$exe,'--worker-arg=--native-worker','--profile','test','--port',"$port",
        '--config',"$root/config.json",'--lock',"$root/core.lock",'--web-root',"$repo/web/dist")) {
        $info.ArgumentList.Add($v)
    }
    $process = [Diagnostics.Process]::Start($info)
    $errors = $process.StandardError.ReadToEndAsync()
    $output = $process.StandardOutput.ReadToEndAsync()
    Write-Output "Test host PID $($process.Id) port $port root $root"
    $until = [DateTime]::UtcNow.AddSeconds(30)
    while (![IO.File]::Exists("$root/core.heartbeat")) {
        if ($process.HasExited -or [DateTime]::UtcNow -gt $until) { throw 'No heartbeat' }
        Start-Sleep -Milliseconds 200
    }
    $identity = Invoke-Call $core 'core.ping' @{} 0 $port
    Assert-That ($identity.dataRoot -ieq $root -and $identity.profile -eq 'test') 'Wrong instance'
    Write-Output "Test worker PID $($identity.pid)"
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
    & "$repo/scripts/test_management_catalog.ps1" -Names $names
    $name = -join ([char[]](0x5BA1, 0x7A3F, 0x5458))
    $prompt = "$name `"sample.md`"`n$name"
    $listener.Start()
    $unusedPort = $listener.LocalEndpoint.Port
    $listener.Stop()
    $params = @{ name = $name; provider = 'fixture'; model = 'model'; systemPrompt = $prompt; tools = @('read_file') }
    Assert-That ((Invoke-Call @{Profile='dev'; Root=$root} 'template.save' $params 3 $port).kind -eq 'connection') 'Expected wrong-profile rejection'
    Assert-That ((Invoke-Call $core 'template.save' $params 3 $unusedPort).kind -eq 'connection') 'Expected wrong-port rejection'
    Assert-That ($name -cnotin (Invoke-Call $core 'template.list' @{}).templates.name) 'Wrong instance was modified'
    $created = Invoke-Call $core 'template.save' $params
    Assert-That ($created.template.system_prompt -ceq $prompt) 'Prompt differs in save response'
    $saved = (Invoke-Call $core 'template.list' @{}).templates | Where-Object { $_.name -ceq $name }
    Assert-That ($saved.system_prompt -ceq $prompt) 'Prompt differs when read back from disk'
    Select-Core $core
    $example = Join-Path $repo 'scripts/agent_management/create_file_reader.ps1'
    $fileReader = & $example -Profile test -Port $core.Port -Name 'file-reader-fixture' -Provider 'fixture' -Model 'model' |
        ConvertFrom-Json
    $group = (Invoke-Call $core 'template.list' @{} 0 $core.Port).toolGroups |
        Where-Object id -ceq 'file-read'
    $expectedNames = @($group.tools.name | Where-Object { $_ -cne 'read_image' })
    Assert-That ($expectedNames.Count -gt 0 -and 'read_file' -cin $fileReader.tools -and
        'read_image' -cnotin $fileReader.tools -and
        !(Compare-Object $expectedNames @($fileReader.tools) -CaseSensitive)) 'File reader tools differ from the live group'
    Assert-That ((Invoke-Call $core 'template.save' $params 4).kind -eq 'rpc') 'Expected duplicate-name RPC error'
    $inputError = Join-Path $fixture 'input-error.txt'
    $value = '[]' | & $cli call template.save 2>$inputError
    Assert-That ($LASTEXITCODE -eq 2 -and -not $value) 'Expected input error for non-object JSON'
    Assert-That ((Get-Content $inputError -Raw | ConvertFrom-Json).kind -eq 'input') 'Missing input error kind'

    # Wire-level task query and wait cases live in tests/task_cli.rs.
    Invoke-Call $core 'core.shutdown' @{} | Out-Null
    Assert-That ($process.WaitForExit(10000) -and $process.ExitCode -eq 0) 'Core did not stop'
    Assert-That ((Invoke-Call $core 'core.ping' @{} 3).kind -eq 'connection') 'Expected stopped-core connection error'
    $passed = $true

} finally {
    if ($process) {
        if (!$process.HasExited) {
            & $cli --profile test --port $port call core.shutdown --empty 2>$null | Out-Null
            if (!$process.WaitForExit(10000)) {
                $process.Kill($true)
                $process.WaitForExit()
            }
        }
        if (!$passed) {
            $errors.Result | Set-Content -LiteralPath "$root/err.txt"
            $output.Result | Set-Content -LiteralPath "$root/out.txt"
            Write-Warning "Core exit $($process.ExitCode). Evidence retained in $fixture"
        }
        $process.Dispose()
    }
    foreach ($key in $savedEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($key, $savedEnvironment[$key])
    }
    $root = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $target = [IO.Path]::GetFullPath($fixture)
    if ($port -and (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue)) { throw "Port $port still listening" }
    if ($passed -and $target.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) -and
        (Split-Path $target -Leaf) -like 'alias-cli-*' -and (Test-Path -LiteralPath $target)) {
        Remove-Item -LiteralPath $target -Recurse -Force
    }
}
Write-Output 'Isolated CLI fixture passed (catalog, help, port, parameters, save and readback). productAcceptance=false'

#requires -Version 7.3
# The caller inventories user-owned acceptance browsers before starting.
# No shell window. One host, its own worker and a passive loopback fixture.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z][a-zA-Z0-9_-]{0,49}$')][string]$ReportName,
    [ValidateSet('Both','Legacy','Native')][string]$Candidate = 'Both',
    [ValidateSet('Both','Port','Lock')][string]$Scenario = 'Both'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows) { throw 'Windows only' }
$repo = Split-Path $PSScriptRoot -Parent
$output = Join-Path $repo "build/1d-transport-discovery/$ReportName"
if (Test-Path -LiteralPath $output) { throw 'Choose an unused report name.' }
[void][IO.Directory]::CreateDirectory($output)
$summary = [ordered]@{
    startedUtc = [DateTime]::UtcNow.ToString('o')
    ownerPid = $PID
    packages = @()
    cases = @()
    passed = $false
}
function Save-ConflictEvidence {
    $file = Join-Path $output 'report.json'
    [IO.File]::WriteAllText("$file.tmp", ($summary | ConvertTo-Json -Depth 12))
    [IO.File]::Move("$file.tmp", $file, $true)
}
function Assert-ConflictCondition([bool]$Condition, [string]$Description) {
    if (!$Condition) { throw $Description }
}
function Get-ConflictInventory {
    @(Get-CimInstance Win32_Process | Where-Object {
        $_.Name -in 'AliasAgent.Desktop.exe','aliasagent.exe','aliasagent-core.exe','aliasagent-worker.exe',
            'emulator.exe','qemu-system-x86_64.exe','dartvm.exe' -or
        ($_.Name -in 'dart.exe','dartaotruntime.exe' -and $_.CommandLine -match 'alias_agent_core|mobile_transport_worker')
    } | Select-Object ProcessId,Name)
}
function New-PassiveListener([int]$Port) {
    $server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$Port)
    $server.ExclusiveAddressUse = $true
    $server.Start()
    return $server
}
function Read-ConflictPackage([string]$Target) {
    $native = $Target -eq 'Native'
    $version = if ($native) { '1.6.0-rc.4' } else { '1.2.0-rc.4' }
    $folder = if ($native) { 'stage5-release' } else { '1d-release-candidates' }
    $program = (Get-Item -LiteralPath (Join-Path $repo "build/$folder/AliasAgent-$version-win-x64")).FullName
    $file = Join-Path $program 'release-manifest.json'
    $manifest = Get-Content -Raw -LiteralPath $file | ConvertFrom-Json -AsHashtable
    Assert-ConflictCondition ($manifest.version -eq $version -and $manifest.transport -eq 'rust' -and
        $manifest.host -eq 'core/aliasagent-core.exe' -and $manifest.cli -eq 'aliasagent.exe' -and
        $manifest.webRoot -eq 'web/dist' -and ([bool]$manifest['nativeRust']) -eq $native) 'Unexpected release layout'
    if ($native) {
        Assert-ConflictCondition ($manifest.worker -eq 'core/aliasagent-worker.exe') 'Unexpected native worker'
        $worker = $manifest.worker
    } else {
        Assert-ConflictCondition ($manifest.runtime -eq 'core/dartvm.exe' -and
            $manifest.core -eq 'core/alias_agent_core.dill') 'Unexpected legacy worker'
        $worker = $manifest.runtime
    }
    $required = @($manifest.host, $worker, $manifest.cli, 'web/dist/index.html', 'AliasAgent.Desktop.dll')
    if (!$native) { $required += $manifest.core }
    $hashes = @{}
    foreach ($relative in $required) {
        $entry = @($manifest.files | Where-Object path -eq $relative)
        $hash = (Get-FileHash -LiteralPath (Join-Path $program $relative)).Hash
        Assert-ConflictCondition ($entry.Count -eq 1 -and $entry[0].sha256 -eq $hash) "Hash mismatch for $relative"
        $hashes[$relative] = $hash
    }
    if ($native) { Assert-ConflictCondition ($hashes[$worker] -eq $hashes[$manifest.host]) 'Host and worker differ' }
    $summary.packages += [ordered]@{ version=$version; program=$program; files=$hashes
        manifestSha256=(Get-FileHash -LiteralPath $file).Hash }
    $assembly = [Reflection.Assembly]::LoadFile((Join-Path $program 'AliasAgent.Desktop.dll'))
    $type = $assembly.GetType('AliasAgent.Desktop.JobObject',$true)
    return @{
        native=$native; version=$version; program=$program; worker=(Join-Path $program $worker)
        hostFile=(Join-Path $program $manifest.host); cli=(Join-Path $program $manifest.cli)
        jobType=$type; ids=$type.GetMethod('GetProcessIds',[Reflection.BindingFlags]'Instance,NonPublic')
        dumper=[Activator]::CreateInstance($assembly.GetType('AliasAgent.Desktop.MiniDumpWriter',$true),[object[]]@(,$null))
    }
}
function Start-ConflictProcess([string]$Executable,[string[]]$Arguments,[string]$Role) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Executable
    $info.WorkingDirectory = $package.program
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.Environment.Clear()
    foreach ($key in 'SystemRoot','WINDIR','ComSpec') {
        $info.Environment[$key] = [Environment]::GetEnvironmentVariable($key)
    }
    foreach ($key in 'TEMP','TMP','HOME','USERPROFILE','APPDATA','LOCALAPPDATA') {
        $info.Environment[$key] = $sandbox
    }
    $info.Environment['PATH'] = Join-Path $env:SystemRoot 'System32'
    $info.Environment['ALIASAGENT_DATA_ROOT'] = $data
    $info.Environment['ALIASAGENT_PROGRAM_ROOT'] = $package.program
    $info.Environment['ALIASAGENT_PROFILE'] = 'test'
    $info.Environment['ALIASAGENT_LAUNCH_ID'] = $case.launchId
    foreach ($arg in $Arguments) { $info.ArgumentList.Add($arg) }
    $info.RedirectStandardInput = $true
    $info.RedirectStandardError = $true
    $info.RedirectStandardOutput = $true
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $child = [Diagnostics.Process]::Start($info)
    $case[$Role] = [ordered]@{ pid=$child.Id; executable=$Executable
        startedUtc=$child.StartTime.ToUniversalTime().ToString('o'); exitCode=$null }
    $outBuffer = [IO.MemoryStream]::new()
    $errBuffer = [IO.MemoryStream]::new()
    return @{
        process=$child; stdout=$outBuffer; stderr=$errBuffer
        stdoutCopy=$child.StandardOutput.BaseStream.CopyToAsync($outBuffer)
        stderrCopy=$child.StandardError.BaseStream.CopyToAsync($errBuffer)
    }
}
function Complete-ConflictProcess($Run,[string]$Role) {
    $proc = $Run.process
    if (!$proc.WaitForExit(10000)) { throw "$Role exit timed out" }
    $case[$Role].exitCode = $proc.ExitCode
    $case[$Role].exitedUtc = $proc.ExitTime.ToUniversalTime().ToString('o')
    foreach ($channel in 'stderr','stdout') {
        if (!$Run[$channel + 'Copy'].Wait(2000)) { throw "$Role $channel remained open" }
        $raw = $Run[$channel].ToArray()
        $Run[$channel].Dispose()
        [IO.File]::WriteAllBytes((Join-Path $sandbox "$Role-$channel.log"), $raw)
        if ($channel -eq 'stderr') {
            try {
                $Run.errorText = [Text.UTF8Encoding]::new($false,$true).GetString($raw)
                $case[$Role].encoding = 'utf-8'
            } catch {
                $encoding = [Text.Encoding]::GetEncoding([Globalization.CultureInfo]::CurrentCulture.TextInfo.ANSICodePage)
                $Run.errorText = $encoding.GetString($raw)
                $case[$Role].encoding = $encoding.WebName
            }
        }
    }
    Save-ConflictEvidence
}
function Save-ConflictDump([int]$ProcessId) {
    $file = Join-Path $sandbox "unexpected-$ProcessId.dmp"
    try { $case.dumps += $package.dumper.Write($ProcessId, $file, [uint32]4096) }
    catch { $case.dumpError = $_.Exception.Message }
}

# Respond to a single identity request. The synthetic endpoint has the right
# protocol and profile but a different root. It never runs a business method.
function Send-ForeignIdentity($Listener) {
    $pending = $Listener.AcceptTcpClientAsync()
    if (!$pending.Wait(7000)) { throw 'No connection from packaged CLI' }
    $client = $pending.Result
    $socket = $null
    $deadline = [Threading.CancellationTokenSource]::new(6000)
    try {
        $stream = $client.GetStream()
        $stream.ReadTimeout = 4000
        $reader = [IO.StreamReader]::new($stream,[Text.Encoding]::ASCII,$false,1024,$true)
        $key = $null
        for ($lineNo = 0; $lineNo -lt 100; $lineNo++) {
            $line = $reader.ReadLine()
            if (!$line) { break }
            if ($line -match '^Sec-WebSocket-Key:\s*(\S+)') { $key = $Matches[1] }
        }
        Assert-ConflictCondition ($null -ne $key) 'No WebSocket upgrade requested'
        $accept = [Convert]::ToBase64String([Security.Cryptography.SHA1]::HashData(
            [Text.Encoding]::ASCII.GetBytes($key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11')))
        $lines = @('HTTP/1.1 101 Switching Protocols','Upgrade: websocket','Connection: Upgrade',
            "Sec-WebSocket-Accept: $accept",'','')
        $packet = [Text.Encoding]::ASCII.GetBytes(($lines -join ([string][char]13 + [char]10)))
        $stream.Write($packet,0,$packet.Length)
        $opts = [Net.WebSockets.WebSocketCreationOptions]::new()
        $opts.IsServer = $true
        $socket = [Net.WebSockets.WebSocket]::CreateFromStream($stream,$opts)
        $buffer = [byte[]]::new(8192)
        $segment = [ArraySegment[byte]]::new($buffer)
        $first = $socket.ReceiveAsync($segment,$deadline.Token).GetAwaiter().GetResult()
        Assert-ConflictCondition ($first.MessageType -eq 'Text' -and $first.EndOfMessage) 'Unexpected CLI frame'
        $message = [Text.Encoding]::UTF8.GetString($buffer,0,$first.Count) | ConvertFrom-Json
        $case.methods = @($message.method)
        Assert-ConflictCondition ($message.method -eq 'core.ping') 'CLI skipped identity verification'
        $json = @{jsonrpc='2.0'; id=$message.id; result=@{
            ok=$true; service='alias-agent-headless-core'; protocolVersion=1; profile='test'
            dataRoot=(Join-Path $sandbox 'unrelated')
        }} | ConvertTo-Json -Compress
        $answer = [ArraySegment[byte]]::new([Text.Encoding]::UTF8.GetBytes($json))
        [void]$socket.SendAsync($answer,[Net.WebSockets.WebSocketMessageType]::Text,$true,$deadline.Token).GetAwaiter().GetResult()
        try {
            $next = $socket.ReceiveAsync($segment,$deadline.Token).GetAwaiter().GetResult()
            if ($next.MessageType -ne 'Close') {
                $case.methods += 'unexpected-business-frame'
                throw 'CLI used a foreign endpoint for a business method'
            }
            [void]$socket.CloseOutputAsync([Net.WebSockets.WebSocketCloseStatus]::NormalClosure,'',$deadline.Token).GetAwaiter().GetResult()
        } catch [Net.WebSockets.WebSocketException] {
            $case.peerDisconnected = $true
        }
    } finally {
        if ($socket) { $socket.Dispose() }
        $client.Dispose()
        $deadline.Dispose()
    }
}

function Test-ConflictRange([string]$Path) {
    $other = [IO.File]::Open($Path,'Open','ReadWrite','ReadWrite')
    try {
        try { $other.Lock(0,1) }
        catch {
            if (($_.Exception.GetBaseException().HResult -band 65535) -eq 33) { return $true }
            throw
        }
        $other.Unlock(0,1)
        return $false
    } finally { $other.Dispose() }
}
function Invoke-ConflictCase($Package, [string]$Mode) {
    $sandbox = Join-Path $output ($package.version + '-' + $Mode)
    $data = Join-Path $sandbox '临时 数据'
    [void][IO.Directory]::CreateDirectory($data)
    [void][IO.Directory]::CreateDirectory((Join-Path $sandbox 'unrelated'))
    $lockFile = Join-Path $data 'core.lock'
    $config = Join-Path $data 'config.json'
    $nonce = [Guid]::NewGuid().ToString('N')
    [IO.File]::WriteAllText($lockFile, "$PID $nonce")
    $case = [ordered]@{
        version=$package.version; mode=$Mode; dataRoot=$data; launchId=$nonce
        startedUtc=[DateTime]::UtcNow.ToString('o'); stage='inventory'; dumps=@()
        sentinelBefore=(Get-FileHash -LiteralPath $lockFile).Hash
        worker=$null; passed=$false; cleanup=$false
    }
    $summary.cases += $case
    $listener = $range = $job = $run = $cliRun = $workerProcess = $null
    $gd = $package.ids
    $failure = $null
    try {
        $case.present = @(Get-ConflictInventory)
        Assert-ConflictCondition ($case.present.Count -eq 0) 'Another application or core is already present'
        $case.stage = 'allocate-fixture'
        $listener = New-PassiveListener 0
        $port = $case.port = $listener.LocalEndpoint.Port
        if ($Mode -eq 'Lock') {
            $listener.Stop()
            $listener = $null
            $range = [IO.File]::Open($lockFile,'Open','ReadWrite','ReadWrite')
            $range.Lock(0,1)
            $case.rangeHeldBefore = Test-ConflictRange $lockFile
            Assert-ConflictCondition $case.rangeHeldBefore 'The fixture did not hold the byte-range lock'
        } else {
            $case.passiveOwner = $PID
        }
        $case.stage = 'wait-for-job'
        Save-ConflictEvidence
        $arguments = @('--worker',$package.worker)
        if ($package.native) { $arguments += '--worker-arg=--native-worker' }
        else {
            $arguments += @('--worker-arg=--no-dds', ('--worker-arg=' + (Join-Path $package.program 'core/alias_agent_core.dill')))
        }
        $scope = @('--profile','test','--port',[string]$port,'--config',$config)
        $arguments += $scope
        $arguments += @('--lock',$lockFile,'--web-root',(Join-Path $package.program 'web/dist'),'--wait-for-shell')
        $run = Start-ConflictProcess $package.hostFile $arguments 'host'
        $log = [Action[string]]{ param($message) $case.jobError = $message }
        $job = $package.jobType.GetMethod('TryAttach').Invoke($null,[object[]]@($run.process,$log))
        Assert-ConflictCondition ($null -ne $job -and $null -ne $gd) 'Unable to attach host to an isolated job'
        $case.stage = 'handoff'
        $parentId = $run.process.Id
        $before = @($gd.Invoke($job,$null))
        Assert-ConflictCondition ($before.Length -eq 1 -and $before[0] -eq $parentId) 'Unexpected job membership'
        Save-ConflictEvidence
        $case.handoffUtc = [DateTime]::UtcNow.ToString('o')
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $run.process.StandardInput.BaseStream.WriteByte(1)
        $run.process.StandardInput.BaseStream.Flush()
        $run.process.StandardInput.Close()
        $case.stage = 'host-startup'
        # The native worker rejects the lock very quickly. Poll only our private
        # job, retaining a process handle if possible. Its fatal line also has a PID.
        do {
            if ($null -eq $case.worker) {
                foreach ($childId in $gd.Invoke($job,$null)) {
                    if ($childId -eq $parentId) { continue }
                    $candidateProcess = $null
                    try {
                        $candidateProcess = [Diagnostics.Process]::GetProcessById($childId)
                        $image = $candidateProcess.MainModule.FileName
                        if ($image -ine $package.worker) {
                            if ($image) { $case.otherJobImage = $image }
                            continue
                        }
                        [void]$candidateProcess.Handle
                        $case.worker = [ordered]@{pid=$childId; source='job'; observedMs=$clock.ElapsedMilliseconds; image=$image}
                        $workerProcess = $candidateProcess
                        $candidateProcess = $null
                        break
                    } catch { $case.childExitedBeforeImageRead = $childId }
                    finally { if ($candidateProcess) { $candidateProcess.Dispose() } }
                }
            }
            if ($clock.ElapsedMilliseconds -gt 15000) { throw 'Host did not reject the conflict within 15s' }
        } while (!$run.process.WaitForExit(1))
        Complete-ConflictProcess $run 'host'
        $err = $run.errorText
        $case.bound = $err.Contains("[rust-core] loopback bound at 127.0.0.1:$port")
        $case.ready = $err.Contains('[rust-core] worker ready')
        $case.rejectedBeforeReady = $err.Contains('worker exited before ready')
        if ($err -match '\[rust-worker\] fatal pid=(\d+):') {
            $reported = [int]$Matches[1]
            if (!$case.worker) { $case.worker = [ordered]@{pid=$reported; source='fatal-stderr'} }
            Assert-ConflictCondition ($case.worker.pid -eq $reported) 'Worker identity mismatch'
            $case.worker.fatalPid = $reported
        }
        if ($workerProcess) {
            try {
                if ($workerProcess.WaitForExit(500)) {
                    $case.worker.exitCode = $workerProcess.ExitCode
                    $case.worker.exitedUtc = $workerProcess.ExitTime.ToUniversalTime().ToString('o')
                }
            } catch { $case.worker.alreadyExiting = $true }
        }
        $case.jobEmpty = @($gd.Invoke($job,$null)).Count -eq 0
        Assert-ConflictCondition ($case.host.exitCode -eq 1 -and !$case.ready -and $case.jobEmpty) 'Unexpected rejection or surviving worker'
        if ($Mode -eq 'Port') {
            $case.stage = 'bind-rejection'
            $case.bindRejected = $err.Contains("cannot bind 127.0.0.1:$port")
            Assert-ConflictCondition ($case.bindRejected -and !$case.bound -and !$case.worker) 'Bind failure was not isolated before worker startup'
            Assert-ConflictCondition (!$listener.Pending()) 'Host sent traffic to the passive listener'
            $case.stage = 'foreign-root-identity'
            Save-ConflictEvidence
            $cliRun = Start-ConflictProcess $package.cli ($scope + @('call','session.list','--empty')) 'cli'
            $cliRun.process.StandardInput.Close()
            Send-ForeignIdentity $listener
            Complete-ConflictProcess $cliRun 'cli'
            $case.foreignRootRejected = $cliRun.errorText.Contains('数据根不匹配')
            Assert-ConflictCondition ($case.cli.exitCode -eq 3 -and $case.foreignRootRejected -and
                $case.methods.Count -eq 1 -and !$listener.Pending()) 'CLI failed to reject a foreign root explicitly'
            $case.stage = 'passive-listener-survived'
            $probe = [Net.Sockets.TcpClient]::new()
            try {
                $probe.Connect([Net.IPAddress]::Loopback,$port)
                $serverEnd = $listener.AcceptTcpClient()
                try {
                    $serverEnd.GetStream().WriteByte(91)
                    $probe.ReceiveTimeout = 2000
                    $case.listenerSurvived = $probe.GetStream().ReadByte() -eq 91
                } finally { $serverEnd.Dispose() }
            } finally { $probe.Dispose() }
            Assert-ConflictCondition $case.listenerSurvived 'The external listener did not survive'
        } else {
            $case.stage = 'worker-lock-rejection'
            $case.lockRejected = if ($package.native) { $err.Contains('Data root already locked') }
                else { $err.Contains('单实例锁已被占用') }
            $case.rangeHeldAfter = Test-ConflictRange $lockFile
            Assert-ConflictCondition ($case.bound -and $case.rejectedBeforeReady -and $case.lockRejected -and
                $case.rangeHeldAfter -and $null -ne $case.worker) 'Expected a worker identity and an explicit lock conflict'
            if ($case.worker['image']) {
                Assert-ConflictCondition ($case.worker.image -eq $package.worker) 'Worker did not use its packaged image'
            }
            if ($null -eq $case.worker['exitCode']) {
                Assert-ConflictCondition ($err -match 'worker exited before ready: exit code: (-?\d+)') 'Missing worker exit status'
                $case.worker.exitCode = [int]$Matches[1]
                $case.worker.exitSource = 'host observed worker exit before ready'
            }
        }
        $case.stage = 'release-checks'
    } catch {
        $failure = $_
        $case.failure = [ordered]@{ stage=$case.stage; message=$_.Exception.Message; line=$_.InvocationInfo.ScriptLineNumber }
        if ($job) {
            foreach ($processId in $gd.Invoke($job,$null)) { Save-ConflictDump $processId }
        } elseif ($run -and !$run.process.HasExited) { Save-ConflictDump $run.process.Id }
        if ($cliRun -and !$cliRun.process.HasExited) { Save-ConflictDump $cliRun.process.Id }
        if (!$case.dumps.Count) { $case.dumpUnavailable = 'No live owned process at the failure checkpoint' }
        Save-ConflictEvidence
    } finally {
        if ($job) { $job.Dispose() }
        if ($listener) { $listener.Stop() }
        if ($range) { $range.Dispose() }
        if ($workerProcess) { $workerProcess.Dispose() }
        try {
            foreach ($role in 'host','cli') {
                $child = if ($role -eq 'host') { $run } else { $cliRun }
                if (!$child) { continue }
                if (!$child.process.HasExited) { $child.process.Kill($true) }
                if ($null -eq $case[$role].exitCode) { Complete-ConflictProcess $child $role }
                $child.process.Dispose()
            }
            if ($case['port']) {
                $reclaimed = New-PassiveListener $case.port
                $reclaimed.Stop()
                $case.portReleased = $true
            }
            $case.sentinelAfter = (Get-FileHash -LiteralPath $lockFile).Hash
            $case.rangeReleased = !(Test-ConflictRange $lockFile)
            $case.noDatabase = !(Test-Path -LiteralPath (Join-Path $data 'aliasagent.db'))
            Assert-ConflictCondition ($case.sentinelBefore -eq $case.sentinelAfter -and
                $case.rangeReleased -and $case.noDatabase) 'Data root or lock was changed'
            $case.cleanup = $true
            $case.passed = $null -eq $failure
        } catch {
            $case.cleanupError = $_.Exception.Message
            if (!$failure) { $failure = $_ }
        } finally {
            $case.finishedUtc = [DateTime]::UtcNow.ToString('o')
            Save-ConflictEvidence
        }
    }
    if ($failure) { throw $failure }
    Write-Host "$($package.version) $Mode conflict verified"
}

try {
    foreach ($target in 'Legacy','Native') {
        if ($Candidate -ne 'Both' -and $Candidate -ne $target) { continue }
        $selected = Read-ConflictPackage $target
        Save-ConflictEvidence
        foreach ($mode in 'Port','Lock') {
            if ($Scenario -eq 'Both' -or $Scenario -eq $mode) { Invoke-ConflictCase $selected $mode }
        }
    }
    $summary.passed = $true
} finally {
    $summary.finishedUtc = [DateTime]::UtcNow.ToString('o')
    Save-ConflictEvidence
    Write-Host "Conflict evidence $output"
}

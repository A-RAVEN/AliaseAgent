# Deterministic stdio peer. No account, shell command execution, or network.
$ErrorActionPreference = 'Stop'
function Write-AcpFrame($Body) {
    $Body.jsonrpc = '2.0'
    [Console]::WriteLine(($Body | ConvertTo-Json -Compress -Depth 12))
}
while ($null -ne ($line = [Console]::ReadLine())) {
    $m = $line | ConvertFrom-Json
    $id = $m.id
    switch ($m.method) {
        'initialize' {
            [Console]::Error.WriteLine('private-stderr-marker')
            Write-AcpFrame @{id=$id;result=@{protocolVersion=1;agentCapabilities=@{loadSession=$true;mcpCapabilities=@{http=$true}}}}
        }
        'session/load' {
            if ($m.params.sessionId -eq 'missing') { Write-AcpFrame @{id=$id;error=@{code=-32002;message='Session not found'}} }
            elseif ($m.params.sessionId -eq 'auth') { Write-AcpFrame @{id=$id;error=@{code=-32000;message='Authentication required'}} }
            else {
                Write-AcpFrame @{method='session/update';params=@{sessionId=$m.params.sessionId;update=@{sessionUpdate='agent_message_chunk';content=@{type='text';text='replayed'}}}}
                Write-AcpFrame @{id=$id;result=@{}}
            }
        }
        'session/new' { Write-AcpFrame @{id=$id;result=@{sessionId='live'}} }
        'session/prompt' {
            $pending = $id
            Write-AcpFrame @{method='session/request_permission';id=$id;params=@{sessionId='live';options=@(@{kind='allow_once';optionId='once'});toolCall=@{toolCallId='t'}}}
        }
        'session/cancel' { Write-AcpFrame @{id=$pending;result=@{stopReason='cancelled'}} }
        default { Write-AcpFrame @{id=$pending;result=@{stopReason='end_turn'}} }
    }
}

if ($null -ne $pending) {
    Write-AcpFrame @{method='session/update';params=@{sessionId='live';update=@{sessionUpdate='agent_message_chunk';content=@{type='text';text='closing'}}}}
}

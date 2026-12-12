[CmdletBinding()]
param(
    [string]$OpenSsl = (Join-Path $env:ProgramFiles 'Git/usr/bin/openssl.exe'),
    [switch]$TwoOrigins
)
$ErrorActionPreference = 'Stop'
$folder = Join-Path ([IO.Path]::GetTempPath()) ("aliasagent-mobile-test-tls-" + [guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($folder)
Push-Location -LiteralPath $folder
try {
    function Invoke-TestOpenSsl([string[]]$Arguments) {
        $diagnostic = & $OpenSsl @Arguments 2>&1
        if ($LASTEXITCODE -ne 0) { throw "Could not prepare fixture TLS material: $diagnostic" }
    }
    $dns = 'aliasagent-fixture.cpolar.cn'
    Invoke-TestOpenSsl @('req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-sha256', '-days', '7',
        '-subj', '/CN=AliasAgent local acceptance CA', '-addext', 'basicConstraints=critical,CA:TRUE,pathlen:0',
        '-addext', 'keyUsage=critical,keyCertSign,cRLSign', '-keyout', 'issuer.key', '-out', 'ca.crt')
    Invoke-TestOpenSsl @('req', '-new', '-newkey', 'rsa:2048', '-nodes', '-sha256',
        '-subj', "/CN=$dns", '-keyout', 'fixture.key', '-out', 'fixture.csr')
    @('basicConstraints=critical,CA:FALSE', 'keyUsage=critical,digitalSignature,keyEncipherment',
        'extendedKeyUsage=serverAuth', "subjectAltName=DNS:$dns") | Set-Content -LiteralPath fixture.ext -Encoding ascii
    Invoke-TestOpenSsl @('x509', '-req', '-in', 'fixture.csr', '-CA', 'ca.crt', '-CAkey', 'issuer.key',
        '-set_serial', '1', '-days', '7', '-sha256', '-extfile', 'fixture.ext', '-out', 'fixture.crt')
    Invoke-TestOpenSsl @('verify', '-CAfile', 'ca.crt', '-verify_hostname', $dns, 'fixture.crt')
    if ($TwoOrigins) {
        $second = 'aliasagent-fixture-second.cpolar.cn'
        $null = [IO.Directory]::CreateDirectory((Join-Path $folder 'secondary'))
        Copy-Item -LiteralPath ca.crt -Destination 'secondary/ca.crt'
        Invoke-TestOpenSsl @('req', '-new', '-newkey', 'rsa:2048', '-nodes', '-sha256',
            '-subj', "/CN=$second", '-keyout', 'secondary/fixture.key', '-out', 'fixture.csr')
        @('basicConstraints=critical,CA:FALSE', 'keyUsage=critical,digitalSignature,keyEncipherment',
            'extendedKeyUsage=serverAuth', "subjectAltName=DNS:$second") | Set-Content -LiteralPath fixture.ext -Encoding ascii
        Invoke-TestOpenSsl @('x509', '-req', '-in', 'fixture.csr', '-CA', 'ca.crt', '-CAkey', 'issuer.key',
            '-set_serial', '2', '-days', '7', '-sha256', '-extfile', 'fixture.ext', '-out', 'secondary/fixture.crt')
        Invoke-TestOpenSsl @('verify', '-CAfile', 'ca.crt', '-verify_hostname', $second, 'secondary/fixture.crt')
        & $OpenSsl verify -CAfile ca.crt -verify_hostname $second fixture.crt *> $null
        if ($LASTEXITCODE -eq 0) { throw 'Primary test leaf also admitted the secondary host' }
        & $OpenSsl verify -CAfile ca.crt -verify_hostname $dns secondary/fixture.crt *> $null
        if ($LASTEXITCODE -eq 0) { throw 'Secondary test leaf also admitted the primary host' }
    }
} finally {
    foreach ($name in @('issuer.key','fixture.csr','fixture.ext')) {
        $temporary = Join-Path $folder $name
        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
    }
    Pop-Location
}
$folder

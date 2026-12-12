import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

// The isolated Rust relay pins this CA. Use a separate server certificate:
// rustls rejects CA certificates presented as the TLS end entity.
export const fixtureHostname = 'aliasagent-fixture.cpolar.cn';
export function temporaryCertificates(scratch) {
  const openssl = process.env.OPENSSL_EXE || 'C:/Program Files/Git/usr/bin/openssl.exe';
  const run = (...args) => execFileSync(openssl, args, { cwd: scratch, windowsHide: true, stdio: 'pipe' });
  const key = ['-newkey', 'rsa:2048', '-nodes'];
  run('req', '-x509', ...key, '-days', '1', '-subj', '/CN=AliasAgent Loopback Test CA',
    '-addext', 'basicConstraints=critical,CA:TRUE', '-keyout', 'ca.key', '-out', 'ca.crt');
  run('req', '-new', ...key, '-subj', '/CN=' + fixtureHostname,
    '-keyout', 'fixture.key', '-out', 'fixture.csr');
  fs.writeFileSync(path.join(scratch, 'server.ext'), [
    'basicConstraints=critical,CA:FALSE', 'extendedKeyUsage=serverAuth',
    'subjectAltName=DNS:' + fixtureHostname,
  ].join('\n'));
  run('x509', '-req', '-in', 'fixture.csr', '-CA', 'ca.crt', '-CAkey', 'ca.key',
    '-CAcreateserial', '-days', '1', '-extfile', 'server.ext', '-out', 'fixture.crt');
  const read = file => fs.readFileSync(path.join(scratch, file));
  return {ca: read('ca.crt'), cert: read('fixture.crt'), key: read('fixture.key')};
}

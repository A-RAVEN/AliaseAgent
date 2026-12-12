// Fixed labels only. Never persist destinations, cookies, headers, URL text,
// DNS packets or local socket addresses. Count the first request per TLS stream.
const increment = (counts, key) => { counts[key] = (counts[key] ?? 0) + 1; };
const phase = () => ({ dns: {}, connects: {}, tlsFailures: {}, requests: {}, apkRequests: {}, apkResponses: {} });

export function tlsFailure(error) {
  const code = String(error?.code);
  if (/UNKNOWN_CA|CERTIFICATE_UNKNOWN|BAD_CERTIFICATE|CERTIFICATE_VERIFY_FAILED|SELF_SIGNED|UNABLE_TO_VERIFY/.test(code)) {
    return 'certificate-rejected';
  }
  if (/CERT_HAS_EXPIRED|CERTIFICATE_EXPIRED|CERT_NOT_YET_VALID/.test(code)) return 'certificate-validity';
  if (/ALTNAME_INVALID/.test(code)) return 'certificate-name';
  if (code === 'ECONNRESET') return 'reset';
  if (code === 'ETIMEDOUT') return 'timeout';
  return 'other';
}

export function observeRequest(stream, observe) {
  let header = '';
  function consume(chunk) {
    header += chunk.subarray(0, 16384 - header.length).toString('latin1');
    const end = header.indexOf('\r\n\r\n');
    if (end < 0 && header.length < 16384) return;
    stream.off('data', consume);
    if (end >= 0) header = header.slice(0, end);
    const path = /^[A-Z]+ ([^? \r\n]+)/.exec(header)?.[1];
    const route = path === '/mobile-health' ? 'health' : path === '/' ? 'root'
      : path === '/ws' ? 'ws' : path === '/pair' ? 'pair'
      : path === '/pair/renew' ? 'renew' : path === '/pair/exchange' ? 'exchange'
      : path?.startsWith('/assets/') ? 'asset' : 'other';
    const apk = /^user-agent:[^\r\n]*\bAliasAgentAndroid\/1\b/im.test(header);
    header = '';
    observe({ route, apk, truncated: end < 0 });
  }
  stream.on('data', consume);
}

export class RouteEvidence {
  #launched;
  #tunnels = new Map();
  #streams = new Map();
  stats = { before: phase(), after: phase() };

  launch() { this.#launched = Date.now(); }
  #phase(time) { return time >= this.#launched ? this.stats.after : this.stats.before; }
  #timing(time) {
    return time >= this.#launched ? { sinceLaunchMs: time - this.#launched } : {};
  }

  dns(line) {
    const match = /^dns:(\d{13}):(listening|send-error|oversize|invalid|fixture-a|fixture-aaaa|fixture-https|fixture-other|secondary|other-cpolar|other)$/.exec(line);
    if (!match) return;
    const [, time, label] = match;
    const stats = this.#phase(Number(time));
    increment(stats.dns, label);
    if (label.startsWith('fixture-')) stats.firstFixtureDns ??= { label, ...this.#timing(Number(time)) };
  }

  proxy(line) {
    const tunnel = /^tunnel:(\d{1,9}):(\d{1,5})$/.exec(line);
    if (tunnel) {
      const [, id, port] = tunnel;
      const stream = this.#streams.get(Number(port));
      if (stream) this.#link(stream, Number(id));
      else this.#tunnels.set(Number(port), Number(id));
      return;
    }
    const match = /^route:(\d{13}):(\d{1,9}):(fixture-host|fixture-ip|fixture-mapped|secondary|other-cpolar|system-check|emulator-local|other-ipv4|other-ipv6|other-name|invalid):(https|http|other|invalid):(otherTarget|otherPort|matchedIp|matchedHost):(apk|unknown)$/.exec(line);
    if (!match) return;
    const [, time, id, destination, portClass, decision, agent] = match;
    const stats = this.#phase(Number(time));
    const event = { id: Number(id), destination, portClass, decision, ...this.#timing(Number(time)),
      attribution: agent === 'apk' ? 'apk-connect-agent' : 'unattributed' };
    increment(stats.connects, decision);
    stats.destinations ??= {};
    increment(stats.destinations, destination + '-' + portClass);
    stats.firstConnect ??= event;
    if (decision.startsWith('matched')) stats.firstAllowedConnect ??= event;
  }

  #link(stream, id) {
    stream.event.connectId = id;
    for (const event of [stream.stats.firstConnect, stream.stats.firstAllowedConnect]) {
      if (event?.id === id && stream.event.apk) event.attribution = 'apk-tls-agent';
    }
  }

  tls(port) {
    const time = Date.now();
    const stats = this.#phase(time);
    const event = { ...this.#timing(time) };
    const stream = { stats, event };
    const id = this.#tunnels.get(port);
    this.#tunnels.delete(port);
    if (!id && port) this.#streams.set(port, stream);
    if (id) this.#link(stream, id);
    stats.firstTls ??= event;
    return {
      request: ({ route, apk, truncated }) => {
        Object.assign(event, { route, apk, truncated });
        increment(stats.requests, route);
        if (apk) {
          increment(stats.apkRequests, route);
          stats.firstApkRequest ??= event;
          if (event.connectId) this.#link(stream, event.connectId);
        }
      },
      response: status => {
        event.status = status;
        if (event.apk) increment(stats.apkResponses, event.route + '-' + status);
        if (event.route === 'ws') stats.firstWebSocket ??= event;
      },
      failed: reason => {
        event.failure = reason;
        stats.firstTlsFailure ??= event;
        increment(stats.tlsFailures, reason);
      },
    };
  }
}

export function failureClass(checkpoint, stats, state, upgraded, readiness = {}) {
  if (checkpoint === 'restore-trusted-endpoint') {
    if (!readiness.coreIdentityMatched) return 'core-identity-unconfirmed';
    if (!readiness.processOwnerMatched) return 'worker-identity-unconfirmed';
    if (!readiness.desktopStatusRead) return 'mobile-status-unavailable';
    if (readiness.fixtureTlsFailed || stats.route.before.firstTlsFailure) return 'fixture-health-tls-failure';
    if (!readiness.originMatched) return 'fixture-origin-unconfirmed';
    if (!readiness.deviceCount) return 'paired-device-unconfirmed';
    if (!readiness.fixturePortPublished) return 'fixture-listener-unpublished';
    return 'fixture-probe-unconfirmed';
  }
  if (checkpoint !== 'apk-and-paired-upgrade') return checkpoint;
  if (!state) return 'apk-start-or-identity-unconfirmed';
  if (state.apkProcess !== 'running') return 'apk-pid-unconfirmed';
  if (state.windowFocus !== 'acceptance-apk' || !state.focusedMain) return 'apk-not-focused';
  if (state.activityFrame !== 'activity-window-drawn') return 'apk-frame-unconfirmed';
  if (upgraded) return 'foreground-or-readback-unconfirmed';
  const { after } = stats.route;
  if (after.apkRequests.ws) return 'apk-ws-upgrade-unconfirmed';
  if (after.firstWebSocket) return 'ws-without-apk-agent';
  if (after.apkResponses['renew-401']) return 'apk-renew-unauthorized';
  if (after.firstApkRequest) return 'apk-http-without-ws';
  if (after.firstTlsFailure) return 'tls-failure-after-launch';
  if (after.firstAllowedConnect) return 'fixture-connect-without-apk-http';
  if (after.firstConnect) return 'no-allowed-connect-after-launch';
  if (after.firstFixtureDns) return 'fixture-dns-without-connect';
  return 'no-fixture-route-observed';
}

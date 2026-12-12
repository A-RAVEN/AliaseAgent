# Private mobile transport messages

Messages are UTF-8 JSON lines on the inherited worker pipes. All numeric IDs and epochs are positive safe integers. The operation ID, resource ID and WS connection ID each have independent namespaces. IDs are never reused for the lifetime of a host/worker pair. These fields are generated internally and must never be accepted from network requests. Logs omit headers, request bodies, permits, and credentials.

## Listener lifecycle

The worker first sends the existing `{"kind":"ready"}` frame. Restoring saved settings runs after this handshake, with the reader available to dispatch replies. The Dart worker owns settings, origin, nonce, retries, the tunnel and monotonically increasing listener epochs. Rust owns the actual loopback listeners. The desktop listener remains active throughout.

```json
{"kind":"mobile.listen","opId":1,"epoch":1}
{"kind":"mobile.listenerResult","opId":1,"epoch":1,"port":49151}
{"kind":"mobile.unlisten","opId":2,"epoch":1}
{"kind":"mobile.listenerResult","opId":2,"epoch":1}
{"kind":"mobile.listen","opId":3,"epoch":2}
{"kind":"mobile.listenerResult","opId":3,"epoch":2,"error":"bindFailed"}
{"kind":"mobile.listenerLost","epoch":2}
```

Only Dart sends listen/unlisten. Only Rust sends listenerResult/listenerLost. Rust allocates the port on `127.0.0.1:0`. A listen for the current epoch returns its port. A request for a newer epoch while the previous listener still exists returns `busy`. A listen at an older or already stopped epoch returns `stale`. Unlisten is idempotent and cannot close any other epoch. A normal unlisten does not emit listenerLost. Releasing an epoch closes its HTTP/WS connections; unexpected listener loss and pipe loss free the listener. Results carry the request's opId and epoch even on failure. Rust uses fixed error identifiers. If an unlisten acknowledgement times out, Dart retains the epoch and invalidates its authenticated sessions. Before opening another listener, Dart retries the same epoch with a new operation ID until Rust confirms release. A late reply belongs only to the original operation.

## HTTP

Network HTTP is never proxied by URL or forwarded to arbitrary paths. The desktop router forwards only existing `/mobile-control/` endpoints. The mobile router forwards only `/mobile-health`, `/pair`, `/pair/exchange`, `/pair/renew`, the existing `/mobile-control/` subtree, the exact root, `/generated-image`, and `/assets/`. Upgrade authorization uses its own route selector. For an unknown route, Rust discards the original path and query, then sends a fixed unmatched route through the existing Dart authorization checks. This preserves the applicable origin, session, or not-found response.

```json
{"kind":"resource.open","rid":11,"route":"desktopControl","method":"POST","metadata":{"localPort":49150,"path":"/mobile-control/pair","query":"","headers":[["host","localhost:49150"],["origin","http://localhost:49150"]]}}
{"kind":"resource.open","rid":12,"route":"mobile","method":"POST","metadata":{"epoch":1,"localPort":49151,"path":"/pair/exchange","query":"","headers":[["host","example.invalid"],["origin","https://example.invalid"],["user-agent","device fixture"]]}}
{"kind":"resource.credit","rid":12,"chunks":2}
{"kind":"resource.requestChunk","rid":12,"data":"e30="}
{"kind":"resource.requestEnd","rid":12}
{"kind":"resource.credit","rid":12,"chunks":2}
{"kind":"resource.head","rid":12,"status":204,"mode":"body","headers":{"cache-control":"no-store","content-length":"0"},"cookieHeaders":["__Host-aa_session=EXAMPLE; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=1800","__Host-aa_device=EXAMPLE; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=7776000"]}
{"kind":"resource.end","rid":12}
```

The metadata is derived from the receiving listener and contains the raw URL path and raw query string without the question mark. Only Host, Origin, Cookie, User-Agent and Sec-Fetch-Site are copied, in that order, preserving separate field values and their relative order for each header name. Host and Origin duplicates are rejected. Forwarded headers are ignored. The existing Dart policy applies to cookie order, origin, nonce, expiry and request methods. Pairing and control request bodies are limited to 4096 raw bytes and return 400 above that limit. HTTP resources keep the existing resource credit/window, stream limits, errors and cancellation. The host uses end/length validation as for existing image resources. Desktop metadata omits epoch; mobile and mobileWs include it.

`resource.head` optional mobile-only extensions are `cookieHeaders` (separate complete Set-Cookie values), `asset` (`mobileIndex` or `mobileAsset`), and `afterDelivery` (only for remote POST enable/disable with status 202). The inherited header object additionally permits Referrer-Policy, X-Frame-Options and Location for mobile HTTP. No raw Set-Cookie in the header object. With an asset selector, Dart sends status 200, body mode and no payload. Rust matches the selector to the original root or assets path and then reads the validated path under its configured web root; it never trusts a path returned by Dart. Rust inserts the mobile marker when serving mobileIndex. Generated image remains Dart-authorized and follows the existing chunk transport. Dart does not attach an asset selector to an error.

```json
{"kind":"resource.head","rid":13,"status":202,"mode":"body","headers":{"content-type":"application/json","content-length":"2"},"afterDelivery":true}
{"kind":"resource.responseChunk","rid":13,"data":"e30="}
{"kind":"resource.end","rid":13}
{"kind":"resource.delivered","rid":13,"epoch":1,"delivered":true}
```

The host forces this HTTP/1.1 response connection to close and reports delivered only after the response body completed and the write side drained. If the client disconnects or the bounded drain fails, the host sends `delivered:false`. Dart applies the authorized deferred operation once after `delivered:true` and discards it on a negative result or timeout. Duplicate or stale confirmations are ignored.

## WebSocket admission

The mobile host reserves a normal, globally unique WS ID before authorization. It opens the mobileWs resource with the same HTTP metadata and an extra `connId` and includes the mobile epoch. This route never consumes a network request body. Dart returns ordinary 403/401 as appropriate or status 200, body mode, and the UTF-8 JSON payload `{"permit":"EXAMPLE"}` via standard resource chunks. The permit is opaque, internal, one-time and short-lived. It binds the epoch and connId to the verified device and session. It is never returned to the browser. Rust accepts HTTP upgrade only after the resource has ended successfully.

```json
{"kind":"resource.open","rid":14,"route":"mobileWs","method":"GET","metadata":{"epoch":1,"localPort":49151,"path":"/ws","query":"","connId":22,"headers":[["host","example.invalid"],["origin","https://example.invalid"],["cookie","__Host-aa_session=EXAMPLE"]]}}
{"kind":"open","id":22,"compact":true,"mobilePermit":"EXAMPLE"}
{"kind":"mobile.releasePermit","epoch":1,"connId":22}
{"kind":"close","id":22,"code":4003,"reason":"revoked"}
```

A successful upgrade sends open with the permit and does not send releasePermit. A failed/cancelled upgrade uses releasePermit, which is idempotent. Dart consumes the permit on open and revalidates; invalid or expired sessions close with 4001, and explicit revocation closes with 4003. After open, normal text, binary and close frames keep their existing connection ID format. A revoked connection cannot receive new replies or events. Desktop WS open frames omit mobilePermit. Epoch shutdown affects only mobile connections of that epoch.

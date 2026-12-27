## ADDED Requirements

### Requirement: Complete group RPC method registry and optional bounded RPC request timeout
`web/src/protocol.ts::GROUP_RPC_METHODS` SHALL stay synchronized with all `group.*` RPC methods registered by the core, and `RpcClient.request` SHALL support an optional `timeoutMs` parameter that rejects timed-out pending calls and cleans up timers on settlement or socket close without imposing arbitrary timeouts on unbounded streaming or upload calls.

#### Scenario: GROUP_RPC_METHODS includes all core group RPC endpoints and RpcClient honors optional timeoutMs
- **WHEN** callers inspect `GROUP_RPC_METHODS` or invoke `RpcClient.request(method, params, { timeoutMs: 50 })` against an unresponsive socket
- **THEN** all core `group.*` methods are present in `GROUP_RPC_METHODS` and the timed-out request rejects cleanly after `timeoutMs` while removing its pending entry.

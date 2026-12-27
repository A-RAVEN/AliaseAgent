## ADDED Requirements

### Requirement: EOF trailing SSE frame flush, RAII callback teardown, and lock-safe crash dump
`model_gateway.cpp` SHALL flush any remaining non-empty buffered SSE line upon stream EOF even if the server omits a trailing newline, SHALL clear callback slots and matching `cancel_request_id` via an RAII scope guard on all exit paths of `ModelGateway::execute`, and SHALL NOT hold `g_ffi_ring_mutex` across `crash_log` calls inside `dump_ffi_ring_buffer()`. `crash_handler.cpp` SHALL guard crash dump execution with an atomic reentrancy flag and avoid heap-allocating rotation inside SEH crash handlers.

#### Scenario: SSE stream ending without trailing newline still delivers final event
- **WHEN** a `/v1/messages` response stream ends with `data: {"type":"message_stop"}` without a terminating `\n`
- **THEN** `model_gateway` flushes the buffered line at EOF and dispatches the final event cleanly.
